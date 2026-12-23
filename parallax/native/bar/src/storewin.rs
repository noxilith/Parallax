//! The Store's window in the shell: the panel it lives in, its buffer, the pointer and the keys, and the threads
//! that bring it data (storeui.rs is what it shows, store/ is where the data comes from). It follows the
//! AppImages window (appimages.rs and its `impl App` code in main.rs) step by step.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::seat::keyboard::KeyEvent;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use wayland_client::protocol::{wl_output, wl_shm};
use wayland_client::Proxy;

use crate::store::jobs::{self, ErrorKind, Event, JobError};
use crate::store::run::{args, Runner};
use crate::store::{build, cache, fetch, glue, session};
use crate::storeui::{self, Cmd, Env, Msg};
use crate::*;

pub struct StoreWin { pub p: Panel, pub st: storeui::State, pub hits: Vec<(f32, f32, f32, f32, storeui::Hit)> }

impl App {
    /// the Store (`parallax msg store`, or `store updates`, `store installed`, `store settings`, `store app <id>`)
    pub fn toggle_store(&mut self, output: &wl_output::WlOutput, arg: &str) {
        if self.store_win.as_ref().is_some_and(|w| w.p.closing.is_none()) {
            // (asked again with a place to go to: it goes there; plain again: it closes)
            if arg.is_empty() { self.close_store(); } else { self.store_goto(arg); }
            return;
        }
        if let Some(w) = &mut self.store_win { w.p.gone(); }
        self.close_others("store");
        let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((0, 0));
        let size = (storeui::W, storeui::H);
        let p = if screen.0 > 0 {
            let p = self.make_panel(output, "parallax-native-store", Layer::Overlay, Anchor::TOP | Anchor::LEFT, size, (0, 0), KeyboardInteractivity::OnDemand);
            p.layer.set_exclusive_zone(-1);
            let (top, left) = menu_place(screen, size, "store", (0, 0), p.framed);
            let mut p = p; p.join_to(join_page("store", p.framed), draw::menu_anim_for("store"));
            p.layer.set_margin(top, 0, 0, left);
            self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
            p.layer.commit();
            p
        } else { self.make_panel(output, "parallax-native-store", Layer::Overlay, Anchor::empty(), size, (0, 0), KeyboardInteractivity::OnDemand) };
        let mut st = storeui::State::new(glue::cfg(), glue::online());
        st.env = Env { helper: glue::helper_installed(), ..Env::default() };
        self.store_win = Some(StoreWin { p, st, hits: Vec::new() });
        self.store_goto(arg);
        self.store_cmds(vec![Cmd::Load, Cmd::Installed, Cmd::Refresh(false)]);
    }

    /// a place in the Store from the command: "", "updates", "installed", "settings", "app <id>"
    fn store_goto(&mut self, arg: &str) {
        let Some(w) = &mut self.store_win else { return };
        let mut cmds = Vec::new();
        match arg.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["updates"] => cmds = w.st.press(storeui::Hit::Rail(2)),
            ["installed"] => cmds = w.st.press(storeui::Hit::Rail(1)),
            ["settings"] => cmds = w.st.press(storeui::Hit::Rail(3)),
            ["app", id] if crate::store::names::flatpak_id(id).is_ok() || crate::store::names::deb_name(id).is_ok() => { w.st.pending = Some(id.to_string()); }
            _ => {}
        }
        self.store_cmds(cmds);
    }

    pub fn close_store(&mut self) {
        if let Some(w) = &mut self.store_win { if w.p.closing.is_none() { w.p.closing = Some(Instant::now()); self.draw_store(); } }
    }

    pub fn draw_store(&mut self) {
        self.panel_frames_sync();
        let _prof = prof::Span::new("draw_store");
        let _glass = match self.store_win.as_ref() { Some(x) => self.glass_panel(&x.p), None => finish::GlassCtx };
        if self.morph_has(self.store_win.as_ref().map(|w| &w.p)) { return; }
        if let Some(s) = self.store_win.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let Some(w) = &mut self.store_win else { return };
        if !w.p.configured { return; }
        w.p.first_draw();
        let progress = w.p.progress(150.0, 110.0);
        if w.p.closing.is_some() && progress <= 0.0 { w.p.gone(); self.store_win = None; return; }
        let sc = w.p.scale;
        let (pw, ph) = (storeui::W as i32 * sc, storeui::H as i32 * sc);
        if w.p.pool.len() < (pw * ph * 4) as usize { w.p.pool.resize((pw * ph * 4) as usize * 2).ok(); }
        let fx_anim = w.p.anim.or_fade(); let fade_a = w.p.alpha(); blur_follow(&mut w.p, &self.compositor, progress, fade_a, fx_anim);
        let jd = w.p.join_now(&self.painter.colors, progress, None);
        let _card = joined::card(jd);
        let Ok((buffer, canvas)) = w.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&w.p.still, canvas.len(), progress, self.in_frame);
        w.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match w.p.fade.frame(canvas, pw as usize, draw::fade_ms()) { Some(more) => { w.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &w.p.still { draw::still_apply(v, canvas, pw as u32, ph as u32, progress, fade_a, fx_anim, 1.0); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        w.hits = storeui::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, progress, &mut w.st);
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if w.p.fresh == 2 { w.p.fresh = 0; w.p.opened = Instant::now(); } draw::still_apply(&v, canvas, pw as u32, ph as u32, progress_now, fade_a, fx_anim, 1.0); w.p.still = Some(v); w.p.fade.reset(); } else { w.p.still = None; if still_mode == draw::Still::Paint { w.p.more = w.p.fade.present(canvas, pw as usize, !draw::no_fade() && (w.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150)), draw::fade_ms()); } }
        }
        if finish::carry_take(canvas, pw as usize, ph as usize, progress >= 1.0 && w.p.closing.is_none()) { return; }
        morph_feed(&mut self.morph, w.p.morph, w.p.still.as_ref(), canvas, pw as usize, ph as usize);
        if let Some(d) = &jd { d.finish(canvas, pw, ph, None); }
        let s = w.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        if w.p.more || w.st.glide.moving() || w.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        w.p.shadow_frame(None, w.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { w.p.layer.commit(); }
        // (the pictures the paint wanted: fetched now)
        let wanted = std::mem::take(&mut w.st.wanted);
        if !wanted.is_empty() { self.store_cmds(vec![Cmd::Fetch(wanted)]); }
    }

    pub fn store_hit(&self, x: f64, y: f64) -> Option<storeui::Hit> {
        let w = self.store_win.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        w.hits.iter().rev().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4)
    }

    /// a press at a place; in the search box it only focuses (typing needs nothing more)
    pub fn press_store(&mut self, hit: storeui::Hit) {
        let Some(w) = &mut self.store_win else { return };
        sounds::play("click");
        let cmds = w.st.press(hit);
        self.store_cmds(cmds);
        // (the confirmation lapses on its own)
        if matches!(hit, storeui::Hit::Remove(..)) { let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(4100)), |_, _, app: &mut App| { app.draw_store(); TimeoutAction::Drop }); }
    }

    pub fn store_key(&mut self, e: &KeyEvent) {
        let (ctrl, alt, shift) = (self.ctrl, self.mods4[2], self.mods4[3]);
        let Some(w) = &mut self.store_win else { return };
        if w.p.closing.is_some() { return; }
        key_sound(e, self.mods4[0] || self.mods4[1]);
        let cmds = match w.st.key(e.keysym, ctrl, alt, shift) {
            Some(c) => c,
            None => {
                // (text for the search box, as in any field: select all, copy, paste, delete)
                if ctrl && matches!(e.keysym, Keysym::f | Keysym::F | Keysym::l) { return; }
                match typed::edit(&mut w.st.query, e.keysym, e.utf8.as_deref(), ctrl, shift, None, 120) {
                    typed::Edit::None => return,
                    typed::Edit::Handled => vec![Cmd::Redraw],
                    typed::Edit::Changed => w.st.typed_changed(),
                }
            }
        };
        self.store_cmds(cmds);
    }

    /// what the window asked for, done
    pub fn store_cmds(&mut self, cmds: Vec<Cmd>) {
        let Some(tx) = self.store_tx.clone() else { return };
        let mut redraw = false;
        for c in cmds {
            match c {
                Cmd::Redraw => redraw = true,
                Cmd::Close => { self.close_store(); return; }
                Cmd::Load => {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let cfg = glue::cfg();
                        let l = session::load(&glue::ShellRunner, &glue::paths(), &cfg, &glue::parallax_keyring(), &glue::baseline_dir());
                        let _ = tx.send(Msg::Loaded(Box::new(l)));
                    });
                }
                Cmd::Installed => {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let cfg = glue::cfg();
                        let sys = crate::store::system::Sys { r: &glue::ShellRunner };
                        let env = Env { helper: glue::helper_installed(), flatpak: cfg.prefs.flatpak_on && sys.flatpak_present() || sys.flatpak_present(), forge: sys.forge_present(), flathub: sys.has_flathub() };
                        let (inst, problems) = sys.installed_state(cfg.prefs.deb_on && env.forge, cfg.prefs.flatpak_on && env.flatpak, glue::online());
                        let _ = tx.send(Msg::Installed(inst, problems, env));
                    });
                }
                Cmd::Refresh(force) => {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let rep = build::refresh(&glue::ShellRunner, &glue::ctx(glue::online(), force), &mut |_| {});
                        let _ = tx.send(Msg::Refreshed(rep.did, rep.problems));
                    });
                    if let Some(w) = &mut self.store_win { w.st.refreshing = true; }
                }
                Cmd::Page(i) => {
                    let Some(w) = &mut self.store_win else { continue };
                    let Some(app) = w.st.app(i).cloned() else { continue };
                    w.st.page = None;
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let p = session::page(&glue::ShellRunner, &glue::paths(), &app, glue::online(), cache::now_secs());
                        let _ = tx.send(Msg::Page(app.key.clone(), Box::new(p)));
                    });
                }
                Cmd::Plan(pkg) => {
                    let tx = tx.clone();
                    std::thread::spawn(move || { let others = session::also_removed(&glue::ShellRunner, &pkg); let _ = tx.send(Msg::Plan(pkg, others)); });
                }
                Cmd::Jobs => self.store_start_jobs(),
                Cmd::Interrupt(id) => { if let Some(c) = self.store_ctl.get(&id) { c.interrupt(); } }
                Cmd::Start(id) => { sounds::play("launch"); if !launcher::start(&id) { eprintln!("store: no desktop entry started for {id}"); } }
                Cmd::OpenUrl(u) => { if u.starts_with("https://") || u.starts_with("http://") { crate::reap::bg(std::process::Command::new("xdg-open").arg(&u).spawn()); } }
                Cmd::AddFlathub => {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let r = glue::ShellRunner.run("flatpak", &args(&["remote-add", "--user", "--if-not-exists", "flathub", "https://dl.flathub.org/repo/flathub.flatpakrepo"]))
                            .and_then(|o| if o.ok() { Ok(()) } else { Err(o.stderr.lines().last().unwrap_or("flatpak failed").trim().to_string()) });
                        let _ = tx.send(Msg::FlathubAdded(r));
                    });
                }
                Cmd::Fetch(list) => {
                    if !glue::online() { continue; }
                    let tx = tx.clone();
                    let hosts = fetch::picture_hosts(&glue::archive().and_then(|(b, _)| fetch::host_of(&b)).into_iter().collect::<Vec<_>>());
                    std::thread::spawn(move || {
                        for (url, dest) in list {
                            if dest.is_file() { continue; }
                            if session::fetch_picture(&glue::ShellRunner, &url, &dest, &hosts).is_ok() { let _ = tx.send(Msg::Picture); }
                        }
                    });
                }
                Cmd::Write(key, value) => {
                    if key == "prefer" {
                        // (one app's choice added to the others)
                        let mut cur = settings::get("store.prefer").as_object().cloned().unwrap_or_default();
                        if let Some(o) = value.as_object() { for (k, v) in o { cur.insert(k.clone(), v.clone()); } }
                        glue::set("prefer", serde_json::Value::Object(cur));
                    } else { glue::set(key, value); }
                    // (the choice shows at once)
                    if key == "prefer" { if let Some(w) = &mut self.store_win { w.st.cfg = glue::cfg(); } }
                }
                Cmd::ClearCache => {
                    cache::clear(&glue::paths());
                    if let Some(w) = &mut self.store_win { w.st.data = None; w.st.load = storeui::Load::Loading; }
                    self.store_cmds(vec![Cmd::Load, Cmd::Refresh(true)]);
                }
            }
        }
        if redraw { self.draw_store(); }
    }

    /// the jobs that can start now, started; a spinner turns while any works
    fn store_start_jobs(&mut self) {
        let Some(tx) = self.store_tx.clone() else { return };
        let Some(w) = &mut self.store_win else { return };
        for id in w.st.queue.ready() {
            let Some(job) = w.st.queue.get(id).cloned() else { continue };
            w.st.queue.mark_started(id);
            let t = tx.clone();
            let sink: jobs::Sink = Arc::new(move |ev| { let _ = t.send(Msg::Job(ev)); });
            match jobs::spawn(&job, Path::new(jobs::HELPER), sink) {
                Ok(ctl) => { self.store_ctl.insert(id, ctl); }
                Err(e) => { let _ = tx.send(Msg::Job(Event::Finished(id, Err(JobError { kind: ErrorKind::Other, text: e })))); }
            }
        }
        self.store_spin();
    }

    pub fn store_spin(&mut self) {
        if !self.store_win.as_ref().is_some_and(|w| w.st.working()) { return; }
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(120)), |_, _, app: &mut App| { app.draw_store(); app.store_spin(); TimeoutAction::Drop });
    }

    /// what a thread sent
    pub fn store_msg(&mut self, m: Msg) {
        if let Msg::Job(Event::Finished(id, res)) = &m {
            self.store_ctl.remove(id);
            sounds::play(if res.is_ok() { "done" } else { "error" });
        }
        // (a job finished with no window open: nothing to tell; the next opening asks forge and flatpak again)
        let Some(w) = &mut self.store_win else { return };
        let cmds = w.st.msg(m);
        self.store_cmds(cmds);
        self.store_spin();
    }

    /// Flatpak apps updated by themselves, once a day (Store settings → Update Flatpak apps by themselves): quietly,
    /// and only while Internet lookups are on
    pub fn store_auto_update(&mut self) {
        let cfg = glue::cfg();
        if !cfg.auto_update || !cfg.prefs.flatpak_on || !glue::online() { return; }
        std::thread::spawn(|| {
            let sys = crate::store::system::Sys { r: &glue::ShellRunner };
            if !sys.flatpak_present() || !sys.has_flathub() { return; }
            match glue::ShellRunner.run("flatpak", &args(&["update", "--user", "-y", "--noninteractive"])) {
                Ok(o) if o.ok() => eprintln!("store: Flatpak apps updated"),
                Ok(o) => eprintln!("store: the daily Flatpak update failed: {}", o.stderr.lines().last().unwrap_or("").trim()),
                Err(e) => eprintln!("store: the daily Flatpak update did not run: {e}"),
            }
        });
    }
}
