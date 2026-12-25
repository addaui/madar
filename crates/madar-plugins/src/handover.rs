// SPDX-License-Identifier: Apache-2.0
//! What an older Madar kept itself is handed to the plugin that keeps it now, when Madar starts and before anyone can open it. Each of
//! these has nothing to do afterwards, and goes once no older instance is left to bring up to date.

use crate::util::*;
use nuah_kernel::*;
use serde_json::json;

pub struct Handover {
    pub id: &'static str,
    /// What is moved, as people call it, and the name of its lines in the log.
    pub what: &'static str,
    pub log: &'static str,
    /// The plugin that kept it, from which version it hands over, and its Operation: asked again until nothing is `left`.
    pub owner: &'static str,
    pub since: &'static str,
    pub operation: &'static str,
}

/// Until 0.6.0 Madar kept its comments, its history and its shared links itself.
pub const COMMENTS: Handover = Handover { id: crate::grants::COMMENTS_MOVE, what: "comments", log: "comments", owner: "@madar/discussion", since: ">=0.6, <1", operation: "discussion.move" };
pub const HISTORY: Handover = Handover { id: crate::grants::HISTORY_MOVE, what: "history", log: "history", owner: "@madar/audit", since: ">=0.4, <1", operation: "audit.move" };

pub const SHARES: Handover = Handover { id: crate::grants::SHARES_MOVE, what: "shared links", log: "shares", owner: "@madar/shares", since: ">=0.3, <1", operation: "shares.move" };

struct Unfinished(String);
impl Service for Unfinished {
    fn stop(self: Box<Self>) {}
    fn health_probe(&self) -> Option<HealthProbe> {
        let why = self.0.clone();
        Some(std::sync::Arc::new(move || (false, why.clone())))
    }
}

impl Plugin for Handover {
    fn manifest(&self) -> Manifest {
        let mut name = self.what.to_string();
        name[..1].make_ascii_uppercase();
        manifest(json!({
            "id": self.id, "version": "0.1.0", "name": format!("{name} of older versions"), "namespaces": [self.id.trim_start_matches("@madar/")],
            "description": format!("Brings the {} of an older Madar to where it is kept now", self.what),
            "requires": {"capabilities": ["serve"]},
            "imports": {"older": {"plugin": self.owner, "version": self.since, "operations": [self.operation], "optional": true}}
        }))
    }
    fn serve(&self, ctx: ServiceContext) -> Result<Option<Box<dyn Service>>> {
        if !ctx.core.plugin_ids().iter().any(|p| p == self.owner) {
            return Ok(None);
        }
        let mut moved = 0;
        loop {
            match ctx.core.call_as_self(self.operation, json!({})) {
                Ok(r) => {
                    moved += r["moved"].as_u64().unwrap_or(0);
                    if r["left"] == 0 {
                        break;
                    }
                }
                // what was not handed over is still where it was, and the next start goes on
                Err(e) => {
                    let why = format!("the {} of an older version was not all moved: {}", self.what, e.message);
                    ctx.core.log(telemetry::Level::Error, self.id, &format!("{}.move_failed", self.log), json!({"moved": moved, "error": e.message}));
                    return Ok(Some(Box::new(Unfinished(why))));
                }
            }
        }
        if moved > 0 {
            ctx.core.log(telemetry::Level::Info, self.id, &format!("{}.moved", self.log), json!({"moved": moved}));
        }
        Ok(None)
    }
}
