//! 工具权限：联网开关与自定义规则。

use cpui::Ui;

use crate::Wink;
use crate::button::{ButtonLook, ButtonSpec, button};

pub(super) fn permissions(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.title("工具权限");
    ui.text("AI 要动手之前先过这一关：只读默认允许，写入与删除默认询问，联网默认询问。更具体的范围优先：会话 > 作品 > 全局。").muted();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        let mut web = app.settings.web;
        if ui.switch(&mut web, "允许 AI 抓取网页").changed() {
            app.settings.web = web;
            let _ = app.store.set_setting("web.enabled", if web { "1" } else { "0" });
        }
    });
    if app.settings.permissions.is_empty() {
        ui.empty("还没有自定义规则")
            .description("AI 第一次要改东西时，审批卡片上的选择会出现在这里。");
        return;
    }
    let mut removed = None;
    for (index, rule) in app.settings.permissions.clone().into_iter().enumerate() {
        ui.card().children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(&rule.tool_name).font_bold().mono();
                ui.text(if rule.tool_action == "*" {
                    "全部动作"
                } else {
                    &rule.tool_action
                })
                .muted();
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
                    ButtonSpec::new("删除").look(ButtonLook::Danger),
                ) {
                    removed = Some(index);
                }
            });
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
    ui.text(format!("当前有 {} 条规则。", app.settings.permissions.len()))
        .muted()
        .text_sm();
}
