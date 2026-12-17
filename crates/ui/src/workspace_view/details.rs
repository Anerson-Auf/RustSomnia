use super::*;

impl InsomniaAppView {
    // Reuse the edit guard so a selection cannot move across folders during a read.
    pub(super) fn fetch_details(
        &mut self,
        requests: Vec<Uuid>,
        ready: impl FnOnce(&mut Self, &mut Window, &mut Cx) + 'static,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.writing {
            return self.note(tr("Save in progress"), false, cx);
        }
        let id = self.ws().id;
        let services = self.services.clone();
        let count = requests.len();
        self.writing = true;
        self.defer_restart();
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let loaded = services.request_details(id, requests).await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.writing = false;
                cx.notify();
                if let Ok(rows) = loaded
                    && v.ws().id == id
                    && rows.len() == count
                    && v.workspaces[v.workspace].install_details(rows)
                {
                    ready(v, w, cx);
                } else {
                    v.note(tr("Could not load request details"), true, cx);
                }
            });
        })
        .detach();
    }
}
