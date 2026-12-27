use crossterm::{
    queue,
    style::{
        Attribute, Color, Colors, SetAttribute, SetBackgroundColor, SetColors, SetForegroundColor,
        SetUnderlineColor, force_color_output,
    },
};

// Keep the process-wide color override isolated in this test binary.
#[test]
fn disabled_colors_do_not_reset_text_attributes() {
    force_color_output(false);
    let mut output = Vec::new();
    queue!(
        output,
        SetAttribute(Attribute::Bold),
        SetColors(Colors::new(Color::Red, Color::Blue)),
        SetAttribute(Attribute::Underlined),
        SetForegroundColor(Color::Red),
        SetBackgroundColor(Color::Reset),
        SetUnderlineColor(Color::Blue),
        SetAttribute(Attribute::Reset),
    )
    .unwrap();
    assert_eq!(output, b"\x1b[1m\x1b[4m\x1b[0m");
}
