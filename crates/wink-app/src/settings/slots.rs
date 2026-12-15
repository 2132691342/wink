//! 用途槽位：把模型绑定到各个用途。

use cpui::{IconName, Style, Ui};

use wink_core::Id;

use crate::Wink;
use crate::theme::card_shadow;
use crate::ui_kit;

/// 用途槽位设置页。
pub(super) fn slots(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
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
        let bound = binding.model_id.is_some();
        ui.container(
            Style::row()
                .w_fill()
                .p(14)
                .gap(14)
                .items_center()
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(14)
                .shadow(8, 2, card_shadow(&theme)),
        )
        .children(|ui| {
            ui_kit::icon_tile(
                ui,
                if bound { IconName::Sparkle } else { IconName::Layers },
                38.0,
                bound,
            );
            ui.column().w(320).gap(2).children(|ui| {
                ui.text(binding.slot_kind.label()).font_bold();
                ui.text(binding.slot_kind.hint()).muted().text_sm();
            });
            ui.spacer();
            let mut model = binding.model_id;
            if ui.select(&mut model, &options).w(300).changed() {
                app.settings.slots[index].model_id = model;
                changed.push((binding.slot_kind, model));
            }
            let mut enabled = binding.is_enabled;
            if ui.switch(&mut enabled, "启用").changed() {
                app.settings.slots[index].is_enabled = enabled;
                changed.push((binding.slot_kind, binding.model_id));
            }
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
