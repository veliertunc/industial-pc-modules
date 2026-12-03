//! Long-running operations (updates, model pulls) tracked as jobs the host app polls.

use anyhow::{bail, Result};
use ipc_common::now_ms;
use ipc_proto::{Job, JobState};
use std::collections::HashMap;
use std::future::Future;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};

const MAX_JOBS: usize = 50;
const MAX_LOG_LINES: usize = 400;

#[derive(Clone, Default)]
pub struct Jobs(Arc<Mutex<HashMap<String, Job>>>);

impl Jobs {
    pub fn list(&self) -> Vec<Job> {
        let mut v: Vec<Job> = self.0.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| b.started_ms.cmp(&a.started_ms));
        v
    }

    pub fn get(&self, id: &str) -> Option<Job> {
        self.0.lock().unwrap().get(id).cloned()
    }

    pub fn running(&self, kind: &str) -> bool {
        self.0.lock().unwrap().values().any(|j| j.kind == kind && matches!(j.state, JobState::Pending | JobState::Running))
    }

    /// Start `f` as a background job and return its initial snapshot.
    pub fn spawn<F, Fut>(&self, kind: &str, f: F) -> Job
    where
        F: FnOnce(JobHandle) -> Fut,
        Fut: Future<Output = Result<String>> + Send + 'static,
    {
        let id = uuid::Uuid::new_v4().to_string();
        let job = Job {
            id: id.clone(),
            kind: kind.into(),
            state: JobState::Running,
            progress: 0,
            message: "started".into(),
            log: vec![],
            started_ms: now_ms(),
            finished_ms: None,
        };
        {
            let mut m = self.0.lock().unwrap();
            if m.len() >= MAX_JOBS {
                let mut done: Vec<(i64, String)> =
                    m.values().filter(|j| j.finished_ms.is_some()).map(|j| (j.started_ms, j.id.clone())).collect();
                done.sort();
                for (_, old) in done.into_iter().take(m.len() + 1 - MAX_JOBS) {
                    m.remove(&old);
                }
            }
            m.insert(id.clone(), job.clone());
        }
        let h = JobHandle { jobs: self.clone(), id };
        let fut = f(h.clone());
        tokio::spawn(async move {
            let r = fut.await;
            h.finish(r);
        });
        job
    }
}

#[derive(Clone)]
pub struct JobHandle {
    jobs: Jobs,
    id: String,
}

impl JobHandle {
    fn update(&self, f: impl FnOnce(&mut Job)) {
        if let Some(j) = self.jobs.0.lock().unwrap().get_mut(&self.id) {
            f(j);
        }
    }

    pub fn progress(&self, pct: u8, msg: impl Into<String>) {
        let msg = msg.into();
        self.log(msg.clone());
        self.update(|j| {
            j.progress = pct.min(100);
            j.message = msg;
        });
    }

    pub fn log(&self, line: impl Into<String>) {
        let line = line.into();
        tracing::debug!(job = %self.id, "{line}");
        self.update(|j| {
            j.log.push(line);
            if j.log.len() > MAX_LOG_LINES {
                let excess = j.log.len() - MAX_LOG_LINES;
                j.log.drain(..excess);
            }
        });
    }

    fn finish(&self, r: Result<String>) {
        self.update(|j| {
            j.finished_ms = Some(now_ms());
            match r {
                Ok(msg) => {
                    j.state = JobState::Succeeded;
                    j.progress = 100;
                    j.log.push(msg.clone());
                    j.message = msg;
                }
                Err(e) => {
                    j.state = JobState::Failed;
                    j.message = format!("{e:#}");
                    j.log.push(format!("ERROR: {e:#}"));
                }
            }
        });
    }

    /// Run a command, streaming stdout/stderr into the job log.
    pub async fn run(&self, prog: &str, args: &[String], envs: &[(&str, &str)]) -> Result<()> {
        self.log(format!("$ {prog} {}", args.join(" ")));
        let mut child = tokio::process::Command::new(prog)
            .args(args)
            .envs(envs.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let h1 = self.clone();
        let t1 = tokio::spawn(async move {
            if let Some(o) = out {
                let mut l = BufReader::new(o).lines();
                while let Ok(Some(x)) = l.next_line().await {
                    h1.log(x);
                }
            }
        });
        let h2 = self.clone();
        let t2 = tokio::spawn(async move {
            if let Some(e) = err {
                let mut l = BufReader::new(e).lines();
                while let Ok(Some(x)) = l.next_line().await {
                    h2.log(x);
                }
            }
        });
        let st = child.wait().await?;
        let _ = tokio::join!(t1, t2);
        if !st.success() {
            bail!("{prog} failed ({st})");
        }
        Ok(())
    }

    /// Run a command and capture stdout (also logged).
    pub async fn output(&self, prog: &str, args: &[String]) -> Result<String> {
        self.log(format!("$ {prog} {}", args.join(" ")));
        let o = tokio::process::Command::new(prog).args(args).stdin(Stdio::null()).output().await?;
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        for l in s.lines().chain(String::from_utf8_lossy(&o.stderr).lines()) {
            self.log(l.to_string());
        }
        if !o.status.success() {
            bail!("{prog} failed ({})", o.status);
        }
        Ok(s)
    }
}
