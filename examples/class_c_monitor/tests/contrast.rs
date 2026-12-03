//! `--verify-ui` measures contrast on the states the scenarios reach. This covers every state each
//! status indicator declares, from the compiled theme tokens, with no GPU.

trustsc::include_medui_screen!();

use trustsc::{CompiledNodeKind, resolve_color_token};
use trustsc_ui_verify::{MIN_TEXT_CONTRAST_X100, contrast_ratio_x100};

fn bytes(token: &str) -> [u8; 4] {
    resolve_color_token(token)
        .expect("compiled screens only name approved tokens")
        .map(|component| (component * 255.0).round() as u8)
}

#[test]
fn every_status_state_color_is_legible_on_its_panel() {
    let screen = medui_screen::screen();
    let mut checked = 0;
    for node in screen.nodes {
        let CompiledNodeKind::StatusIndicator(specification) = node.kind else {
            continue;
        };
        let panel = screen
            .nodes
            .iter()
            .rev()
            .find_map(|other| match other.kind {
                CompiledNodeKind::Panel(panel)
                    if node.bounds.x >= other.bounds.x && node.bounds.y >= other.bounds.y
                        && node.bounds.x < other.bounds.x + other.bounds.width as i32
                        && node.bounds.y < other.bounds.y + other.bounds.height as i32 =>
                {
                    Some(panel.color_token)
                }
                _ => None,
            })
            .expect("the status sits on the top bar panel");

        for (index, token) in specification.color_tokens.iter().enumerate() {
            let ratio = contrast_ratio_x100(bytes(token), bytes(panel));
            assert!(
                ratio >= MIN_TEXT_CONTRAST_X100,
                "{} state {index}: {token} on {panel} reaches only {ratio}/100",
                node.id
            );
            // A state color equal to the neutral default means `colors:` was left out.
            assert_ne!(*token, "Theme.Colors.Neutral", "{} state {index}", node.id);
            checked += 1;
        }
    }
    assert_eq!(checked, 3);
}
