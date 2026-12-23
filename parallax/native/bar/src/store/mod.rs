//! The Parallax Store's backend (docs/STORE.md): catalogue loading and merging, search, installed state, the job
//! queue, the cache. Everything but `glue` knows nothing of the shell and runs in unit tests without a window, a
//! network or root; `glue` is the shell's door to the internet (net.rs), its settings and its folders.
//!
//! `names` and `plan` are shared with the root helper (`parallax/native/store-helper`): the same files are
//! compiled into both, so the shell and the helper cannot disagree about what a package name is, or read forge's
//! plan differently.

#![allow(dead_code)]

#[path = "../../../store-helper/src/names.rs"]
pub mod names;
#[path = "../../../store-helper/src/plan.rs"]
pub mod plan;

pub mod build;
pub mod cache;
pub mod catalogue;
pub mod conf;
pub mod curated;
pub mod debian;
pub mod fetch;
pub mod flathub;
pub mod glue;
pub mod jobs;
pub mod lang;
pub mod model;
pub mod run;
pub mod session;
pub mod system;
pub mod xml;
pub mod yaml;
