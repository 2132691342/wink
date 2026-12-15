//! 工具权限：联网开关与自定义规则。

use cpui::{IconName, Style, Ui};

use crate::Wink;
use crate::button::{ButtonLook, ButtonSpec, button};
use crate::theme::card_shadow;
use crate::ui_kit;

/// 工具权限设置页。
pub(super) fn permissions(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui_kit::section_heading(ui, "联网与审批", "更具体的范围优先：会话 > 作品 > 全局");
    ui_kit::panel(ui, |ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            ui_kit::icon_tile(ui, IconName::Globe, 38.0, app.settings.web);
            ui.column().gap(2).layout_priority(1.0).children(|ui| {
                ui.text("允许 AI 抓取网页").font_bold();
                ui.text("关闭时 AI 只能查本地作品里的资料。").muted().text_sm();
            });
            let mut web = app.settings.web;
            if ui.switch(&mut web, "允许").changed() {
                app.settings.web = web;
                let _ = app.store.set_setting("web.enabled", if web { "1" } else { "0" });
            }
        });
        ui.separator();
        ui.text("只读工具默认放行，写入与删除默认询问。你在审批卡片上的选择会记到这里。")
            .muted()
            .text_sm();
    });

    ui_kit::section_heading(ui, "已记住的规则", &format!("共 {} 条", app.settings.permissions.len()));
    if app.settings.permissions.is_empty() {
        ui_kit::empty_state(
            ui,
            IconName::Shield,
            "还没有自定义规则",
            "AI 第一次要改东西时，审批卡片上的选择会出现在这里。",
            |_| {},
        );
        return;
    }
    let mut removed = None;
    for (index, rule) in app.settings.permissions.clone().into_iter().enumerate() {
        ui.container(
            Style::row()
                .w_fill()
                .p(12)
                .gap(10)
                .items_center()
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(12)
                .shadow(6, 1, card_shadow(&theme)),
        )
        .children(|ui| {
            ui_kit::icon_tile(ui, IconName::Wrench, 32.0, false);
            ui.text(&rule.tool_name).font_bold().mono();
            ui.text(if rule.tool_action == "*" {
                "全部动作"
            } else {
                &rule.tool_action
            })
            .muted()
            .text_sm();
            ui.badge(rule.permission_decision.label())
                .tone(match rule.permission_decision {
                    wink_core::ai::Permission::Allow => cpui::Tone::Success,
                    wink_core::ai::Permission::Ask => cpui::Tone::Warning,
                    wink_core::ai::Permission::Deny => cpui::Tone::Danger,
                });
            ui.badge(rule.permission_scope.label());
            ui.spacer();
            if button(
                ui,
                ("permission-delete", index),
                ButtonSpec::new("删除").icon(IconName::Trash).look(ButtonLook::Ghost),
            ) {
                removed = Some(index);
            }
        });
    }
    if let Some(index) = removed {
        let rule = &app.settings.permissions[index];
        let _ = app.store.clear_tool_permission(
            &rule.tool_name,
            &rule.tool_action,
            rule.permission_scope,
            rule.permission_scope_id,
        );
        app.settings.reload(&app.store);
    }
}
