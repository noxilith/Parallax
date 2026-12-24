//! Running outside programs, behind one small trait so every parser and every decision above it can be tested
//! with canned output (docs/STORE.md section 3). `Real` runs them for real, with a time limit.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct Out { pub code: i32, pub stdout: String, pub stderr: String }

impl Out { pub fn ok(&self) -> bool { self.code == 0 } }

pub trait Runner {
    /// `program` with `args`, its output when it ran (even if it failed), or why it could not run
    fn run(&self, program: &str, args: &[String]) -> Result<Out, String>;
}

/// a short-hand for the tests and for callers with `&str` arguments
pub fn args(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

/// runs a prepared command (stdin closed, output captured) and waits at most `limit`; past it the program is
/// killed. Output beyond 32 MB is dropped (a runaway program).
pub fn exec(mut cmd: Command, limit: Duration) -> Result<Out, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let t1 = std::thread::spawn(move || { let mut v = Vec::new(); if let Some(s) = so.as_mut() { let _ = s.take(32 << 20).read_to_end(&mut v); } v });
    let t2 = std::thread::spawn(move || { let mut v = Vec::new(); if let Some(s) = se.as_mut() { let _ = s.take(8 << 20).read_to_end(&mut v); } v });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() > limit { let _ = child.kill(); let _ = child.wait(); let _ = t1.join(); let _ = t2.join(); return Err(format!("timed out after {} s", limit.as_secs())); }
                std::thread::sleep(Duration::from_millis(8));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let (o, e) = (t1.join().unwrap_or_default(), t2.join().unwrap_or_default());
    Ok(Out { code: status.code().unwrap_or(-1), stdout: String::from_utf8_lossy(&o).into_owned(), stderr: String::from_utf8_lossy(&e).into_owned() })
}

/// the real thing: the program as named, `LC_ALL=C` so the words forge and flatpak print are the ones the parsers know
pub struct Real { pub limit: Duration }

impl Default for Real { fn default() -> Real { Real { limit: Duration::from_secs(60) } } }

impl Runner for Real {
    fn run(&self, program: &str, args: &[String]) -> Result<Out, String> {
        let mut c = Command::new(program);
        c.args(args).env("LC_ALL", "C").env("LANG", "C");
        exec(c, self.limit)
    }
}

/// a runner for tests: the answers by a function of (program, args)
pub struct Fake<F: Fn(&str, &[String]) -> Result<Out, String>>(pub F);

impl<F: Fn(&str, &[String]) -> Result<Out, String>> Runner for Fake<F> {
    fn run(&self, program: &str, args: &[String]) -> Result<Out, String> { (self.0)(program, args) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_programs_run_and_report() {
        let r = Real { limit: Duration::from_secs(10) };
        let o = r.run("sh", &args(&["-c", "echo out; echo err >&2; exit 3"])).unwrap();
        assert_eq!((o.code, o.stdout.trim(), o.stderr.trim()), (3, "out", "err"));
        assert!(r.run("/nonexistent/program", &[]).is_err());
    }

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let r = Real { limit: Duration::from_millis(300) };
        let t = Instant::now();
        let e = r.run("sh", &args(&["-c", "sleep 30"])).unwrap_err();
        assert!(e.contains("timed out"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}
