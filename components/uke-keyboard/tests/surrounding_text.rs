use uke_keyboard::input::{Deletion, SurroundingText};

#[test]
fn suggests_only_an_unselected_prefix_at_the_end_of_a_word() {
    let before = "🙂 İz";
    let cursor = u32::try_from(before.len()).unwrap();
    let ready = SurroundingText::new(before.into(), cursor, cursor).unwrap();
    assert_eq!(ready.word_prefix(), Some("İz"));

    let selected = SurroundingText::new(before.into(), cursor, 5).unwrap();
    assert_eq!(selected.word_prefix(), None);
    let partial = SurroundingText::new("🙂 İzci".into(), cursor, cursor).unwrap();
    assert_eq!(partial.word_prefix(), None);
}

#[test]
fn translates_a_turkish_letter_and_an_emoji_from_qt_units_to_wire_bytes() {
    let before_emoji = SurroundingText::new("ağ😀b".into(), 3, 1).unwrap();
    assert_eq!(before_emoji.cursor(), 2);
    assert_eq!(before_emoji.anchor(), 1);
    assert_eq!(
        before_emoji.replacement(-1, 3),
        Some(Deletion {
            index: -2,
            length: 6
        }),
    );

    let after_emoji = SurroundingText::new("ağ😀b".into(), 7, 7).unwrap();
    assert_eq!(
        after_emoji.replacement(-2, 2),
        Some(Deletion {
            index: -4,
            length: 4
        }),
    );
}

#[test]
fn refuses_invalid_byte_positions_and_half_an_emoji() {
    assert!(SurroundingText::new("ağ😀b".into(), 2, 3).is_none());
    assert!(SurroundingText::new("ağ😀b".into(), 3, 9).is_none());
    let text = SurroundingText::new("ağ😀b".into(), 7, 7).unwrap();
    assert_eq!(text.replacement(-1, 1), None);
}

#[test]
fn refuses_replacements_that_kwin_cannot_represent() {
    let text = SurroundingText::new("abcd".into(), 2, 2).unwrap();
    assert_eq!(text.replacement(1, 1), None);
    assert_eq!(text.replacement(-2, 1), None);
    assert_eq!(text.replacement(-3, 3), None);
    assert_eq!(text.replacement(0, 0), None);
    assert_eq!(text.replacement(0, -1), None);
    assert_eq!(text.replacement(0, 3), None);
    assert_eq!(
        text.replacement(0, 2),
        Some(Deletion {
            index: 0,
            length: 2
        })
    );
}

#[test]
fn swipe_steps_include_spacing_and_preserve_the_text_after_the_cursor() {
    let line = "önce\nAnkara'da  güzel bir gün  ";
    let cursor = line.len() as u32;
    let text = SurroundingText::new(format!("{line}sonra"), cursor, cursor).unwrap();
    assert_eq!(text.erase_suffix(0), None);
    assert_eq!(text.erase_suffix(1), Some("gün  "));
    assert_eq!(text.erase_suffix(2), Some("bir gün  "));
    assert_eq!(text.erase_suffix(3), Some("güzel bir gün  "));
    assert_eq!(text.erase_suffix(99), Some("Ankara'da  güzel bir gün  "));
    assert_eq!(text.replacement(-5, 5), Some(Deletion { index: -6, length: 6 }));
}

#[test]
fn swipe_preserves_graphemes_and_refuses_an_existing_selection() {
    let line = "e\u{301} 👩‍💻 🇹🇷!";
    let end = line.len() as u32;
    let text = SurroundingText::new(line.into(), end, end).unwrap();
    assert_eq!(text.erase_suffix(1), Some("!"));
    assert_eq!(text.erase_suffix(2), Some("🇹🇷!"));
    assert_eq!(text.erase_suffix(3), Some("👩‍💻 🇹🇷!"));
    assert_eq!(text.erase_suffix(4), Some(line));
    for (cursor, anchor) in [(0, 0), (1, 1), (end, 0)] {
        let text = SurroundingText::new(line.into(), cursor, anchor).unwrap();
        assert_eq!(text.erase_suffix(1), None);
    }
    let blank = SurroundingText::new("a\n  ".into(), 4, 4).unwrap();
    assert_eq!(blank.erase_suffix(2), None);
}

#[test]
fn preserves_both_directions_of_multibyte_selections() {
    let mixed = "İ🙂𝄞ağ";
    for cursor in 0..=mixed.len() {
        for anchor in 0..=mixed.len() {
            let text = SurroundingText::new(mixed.into(), cursor as u32, anchor as u32);
            match (mixed.get(..cursor), mixed.get(..anchor)) {
                (Some(before), Some(selected)) => {
                    let text = text.unwrap();
                    assert_eq!(text.cursor(), before.encode_utf16().count() as i32);
                    assert_eq!(text.anchor(), selected.encode_utf16().count() as i32);
                }
                _ => assert!(text.is_none()),
            }
        }
    }
}

#[test]
fn limits_prefix_length_in_characters() {
    for size in [1, 2, 31, 32, 33, 4096] {
        let word = "ğ".repeat(size);
        let line = format!("🙂 {word}");
        let end = line.len() as u32;
        let text = SurroundingText::new(line, end, end).unwrap();
        assert_eq!(text.word_prefix(), (2..=32).contains(&size).then_some(word.as_str()));
    }
}
