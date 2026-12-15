use super::*;

impl Controller {
    pub(super) fn sync_preview(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let row = ui.get_current();
        let parent =
            (ui.get_file_page() && ui.get_view() == 2 && ui.get_count() == 1 && row.is_folder)
                .then(|| row.locator.to_string());
        if parent == *self.preview_parent.borrow() {
            return;
        }
        if let Some(job) = self.preview_job.take() {
            job.abort();
        }
        self.preview_parent.replace(parent);
        self.preview.replace(self.browser.borrow().fork());
        ui.set_preview_rows(Default::default());
        ui.set_preview_reset(ui.get_preview_reset().wrapping_add(1));
        ui.set_preview_busy(false);
        ui.set_preview_failed(false);
        ui.set_preview_more(false);
        self.load_preview();
    }

    pub(super) fn load_preview(self: &Rc<Self>) {
        let Some(folder) = self.preview_parent.borrow().clone() else {
            return;
        };
        let mut browser = self.preview.borrow_mut();
        if browser.loading() {
            return;
        }
        let request = if browser.has_more() {
            browser.more()
        } else if browser.entries().is_empty() {
            browser.open(Some(folder))
        } else {
            None
        };
        let Some(request) = request else { return };
        drop(browser);
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        ui.set_preview_busy(true);
        ui.set_preview_failed(false);
        let fallback = request.unavailable();
        let task = self.io.spawn(request.execute());
        self.preview_job.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = task.await.unwrap_or(fallback);
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            let mut browser = c.preview.borrow_mut();
            if !browser.finish(result) {
                return;
            }
            c.preview_job.take();
            let ui = w.global::<Ui>();
            let rows = browser
                .entries()
                .iter()
                .map(|entry| drives::describe(entry, ui.get_demo(), ui.get_page() == 3))
                .collect::<Vec<_>>();
            ui.set_preview_rows(Rc::new(VecModel::from(rows)).into());
            ui.set_preview_more(browser.has_more());
            ui.set_preview_failed(browser.error().is_some());
            ui.set_preview_busy(false);
        })
        .unwrap();
    }

    /// Promote the listing already shown in the last column, keeping its cursor.
    pub(super) fn enter_preview(self: &Rc<Self>, idx: usize) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_locked() || ui.get_preview_busy() || self.preview_parent.borrow().is_none() {
            return;
        }
        let Some(child) = ui.get_preview_rows().row_data(idx) else {
            return;
        };
        self.cancel();
        self.history.borrow_mut().push((
            ui.get_current().name.to_string(),
            self.preview_parent.take(),
        ));
        self.location();
        self.browser.replace(self.preview.take());
        ui.set_preview_rows(Default::default());
        ui.set_preview_more(false);
        ui.set_preview_failed(false);
        ui.set_tag(-1);
        self.selected.replace(HashSet::from([child.id.to_string()]));
        self.anchor.set(Some(idx));
        self.reset_scroll();
        self.refresh();
    }
}
