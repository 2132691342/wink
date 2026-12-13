//! 用途槽位：把模型绑定到各个用途。

use cpui::Ui;

use wink_core::Id;

use crate::Wink;

pub(super) fn slots(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.title("用途槽位");
    ui.text("不同的工作可以用不同的模型：主对话、审阅、润色、记忆整理……没有绑定的槽位跟随主对话。")
        .muted();

    let options: Vec<(Option<Id>, String)> = std::iter::once((None, "跟随主对话".to_owned()))
        .chain(app.settings.models.iter().map(|model| {
            let provider = app.settings.providers.iter().find(|p| p.id == model.provider_id);
            let label = match provider {
                Some(provider) => format!("{} · {}", provider.provider_name, model.model_name),
                None => model.model_name.clone(),
            };
            (Some(model.id), label)
        }))
        .collect();
    let mut changed = Vec::new();
    for index in 0..app.settings.slots.len() {
        let binding = app.settings.slots[index];
        ui.card().gap(4).children(|ui| {
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.column().w(120).children(|ui| {
                    ui.text(binding.slot_kind.label()).font_bold();
                });
                ui.column().w_fill().children(|ui| {
                    ui.text(binding.slot_kind.hint()).muted().text_sm();
                });
                let mut model = binding.model_id;
                if ui.select(&mut model, &options).w(280).changed() {
                    app.settings.slots[index].model_id = model;
                    changed.push((binding.slot_kind, model));
                }
                let mut enabled = binding.is_enabled;
                if ui.switch(&mut enabled, "启用").changed() {
                    app.settings.slots[index].is_enabled = enabled;
                    changed.push((binding.slot_kind, binding.model_id));
                }
            });
        });
    }
    for (slot, model) in changed {
        let enabled = app
            .settings
            .slots
            .iter()
            .find(|b| b.slot_kind == slot)
            .is_none_or(|b| b.is_enabled);
        if let Err(error) = app.store.set_slot(slot, model, enabled) {
            app.notify(format!("保存失败：{error}"), true);
        }
    }
}
