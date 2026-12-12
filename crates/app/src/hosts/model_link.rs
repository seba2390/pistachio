//! The model relay over a host's connection: whether its pi uses this computer's models, and
//! linking them.

use super::*;

impl Hosts {
    /// Environment for a new pi on `id` so it uses this computer's models: a task that first
    /// checks the connection still has its port forward (quick when nothing changed) and
    /// writes the host's settings if needed. `Ok(empty)`: pi uses the host's own models.
    pub fn session_env(
        &mut self,
        id: &HostId,
        cx: &mut Context<Self>,
    ) -> Result<relay::RemoteEnv, Task<relay::RemoteEnv>> {
        match self.links.get(id) {
            Some(LinkState::Failed { stamp, .. }) if *stamp == relay::local_stamp() => {
                Ok(Vec::new())
            }
            None if !self.status(id).is_connected() => Ok(Vec::new()),
            _ => Err(self.link_models(id, cx)),
        }
    }

    /// Whether pi on `id` uses this computer's models (so the models dialog edits them).
    pub fn uses_local_models(&self, id: &HostId) -> bool {
        matches!(self.links.get(id), Some(LinkState::Linked(_)))
    }

    /// This computer's models that pi on `id` was given, if it uses them.
    pub fn served_models(&self, id: &HostId) -> Option<relay::Served> {
        match self.links.get(id) {
            Some(LinkState::Linked(link)) => Some(link.models.clone()),
            _ => None,
        }
    }

    /// Why pi on `id` uses the host's own models instead of this computer's.
    pub fn link_error(&self, id: &HostId) -> Option<SharedString> {
        match self.links.get(id) {
            Some(LinkState::Failed { error, .. }) => Some(error.clone()),
            _ => None,
        }
    }

    /// Writes the host's pi settings for this computer's models (see [`relay::link`]) in the
    /// background; the task yields the environment for pi there.
    pub(super) fn link_models(
        &mut self,
        id: &HostId,
        cx: &mut Context<Self>,
    ) -> Task<relay::RemoteEnv> {
        let (Some(ssh), Some(probe)) = (self.ssh_mut(id), self.probe(id).cloned()) else {
            return Task::ready(Vec::new());
        };
        let Some(config) = cx.try_global::<crate::app::config::AppConfig>() else {
            return Task::ready(Vec::new());
        };
        let launch = relay::Launch {
            program: config.pi_program.clone(),
            env: config.child_env.clone(),
            dir: pi_sessions::app_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("relay"),
            tcp: relay::TCP,
        };
        let previous = match self.links.get(id) {
            Some(LinkState::Linked(link)) => Some(link.clone()),
            _ => None,
        };
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            let host = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move { relay::link(&ssh, &host, &probe, previous.as_ref(), &launch) })
                .await;
            this.update(cx, |this, cx| {
                let env = match result {
                    Ok(link) => {
                        log::info!(
                            "pi on {} uses this computer's models (port {})",
                            id.0,
                            link.port
                        );
                        let env = link.env.clone();
                        this.links.insert(id.clone(), LinkState::Linked(link));
                        env
                    }
                    Err(error) => {
                        log::warn!("pi on {} uses its own models: {error}", id.0);
                        this.links.insert(
                            id.clone(),
                            LinkState::Failed {
                                error: error.into(),
                                stamp: relay::local_stamp(),
                            },
                        );
                        Vec::new()
                    }
                };
                cx.emit(HostsEvent::Changed);
                env
            })
            .unwrap_or_default()
        })
    }
}
