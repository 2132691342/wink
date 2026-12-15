//! 设置页：密钥的显示、模型能力的推断、分区与初始状态。

use crate::settings::providers::{guess_caps, mask};
use crate::settings::{Section, Settings};

/// 设置页的约定：密钥只露头尾、模型能力按名字推断、每个分区都有标签与图标；
/// 全新的库读出来是空的默认值，八个用途槽位齐备。
#[test]
fn settings_conventions_hold_on_a_fresh_store() {
    // 密钥只露头尾。
    assert_eq!(mask("sk-1234567890abcdef"), "sk-1••••cdef");
    assert_eq!(mask("short"), "••••");
    assert_eq!(mask(""), "••••");

    // 模型能力按名字推断。
    let chat = guess_caps("deepseek-chat");
    assert!(chat.supports_tools && chat.supports_streaming && !chat.supports_vision && !chat.supports_reasoning);
    assert!(guess_caps("deepseek-reasoner").supports_reasoning);
    assert!(guess_caps("o3-mini").supports_reasoning);
    assert!(guess_caps("gemini-2.5-pro").supports_vision);
    let embedding = guess_caps("text-embedding-3-small");
    assert!(!embedding.supports_tools && !embedding.supports_streaming);

    // 每个分区都有标签与图标。
    for section in Section::ALL {
        assert!(!section.label().is_empty());
        let _ = section.icon();
    }
    assert_eq!(Section::ALL.len(), 7);

    // 全新的库读出来是空的默认值，槽位齐备。
    let store =
        wink_store::Store::in_memory(wink_store::Paths::new(std::env::temp_dir().join("wink-settings-test"))).unwrap();
    let settings = Settings::load(&store).unwrap();
    assert!(settings.providers.is_empty());
    assert_eq!(settings.slots.len(), wink_core::ai::Slot::ALL.len());
    assert!(settings.agents.is_empty());
    assert!(!settings.web);
}
