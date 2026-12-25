use super::*;

fn plist(text: &str) -> StructureIndex {
    StructureIndex::build(StructureKind::Plist, text.to_owned()).expect("plist index")
}

fn xml(text: &str) -> StructureIndex {
    StructureIndex::build(StructureKind::Xml, text.to_owned()).expect("xml index")
}

/// Every row under `parent`, as (kind, key, value).
fn rows(
    index: &StructureIndex,
    parent: Option<u32>,
) -> Vec<(RowKind, Option<String>, Option<String>)> {
    index
        .page(parent, 0, MAX_PAGE_ROWS)
        .expect("page")
        .0
        .into_iter()
        .map(|row| (row.kind, row.key, row.value))
        .collect()
}

#[allow(clippy::unnecessary_wraps)] // Builds the expected `Option` fields of rows.
fn s(value: &str) -> Option<String> {
    Some(value.to_owned())
}

const INFO: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\r\n\
<plist version=\"1.0\">\r\n\
<dict>\r\n\
\t<!-- the name -->\r\n\
\t<key>Name &amp; Title</key>\r\n\
\t<string>Fish &lt;&amp;&gt; chips 🐟</string>\r\n\
\t<key>Count</key> <integer>-42</integer>\r\n\
\t<key>Ratio</key><real>1.5</real>\r\n\
\t<key>On</key><true/>\r\n\
\t<key>When</key><date>2026-12-25T10:00:00Z</date>\r\n\
\t<key>Blob</key><data>\r\n\t\tAAEC\r\n\t\tAw==\r\n\t</data>\r\n\
\t<key>Empty</key><string/>\r\n\
\t<key>Raw</key><string><![CDATA[<b>&</b>]]></string>\r\n\
\t<key>List</key>\r\n\
\t<array>\r\n\t\t<string>a</string>\r\n\t\t<dict/>\r\n\t</array>\r\n\
</dict>\r\n\
</plist>\r\n";

#[test]
fn a_property_list_has_one_row_per_value_with_its_key_type_and_value() {
    let index = plist(INFO);
    let top = index.page(None, 0, 10).expect("roots").0;
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].kind, RowKind::Dictionary);
    assert_eq!(top[0].child_count, 9);
    assert_eq!(
        rows(&index, Some(top[0].id)),
        vec![
            (RowKind::String, s("Name & Title"), s("Fish <&> chips 🐟")),
            (RowKind::Integer, s("Count"), s("-42")),
            (RowKind::Real, s("Ratio"), s("1.5")),
            (RowKind::Boolean, s("On"), s("true")),
            (RowKind::Date, s("When"), s("2026-12-25T10:00:00Z")),
            (RowKind::Data, s("Blob"), s("AAECAw==")),
            (RowKind::String, s("Empty"), s("")),
            (RowKind::String, s("Raw"), s("<b>&</b>")),
            (RowKind::Array, s("List"), None),
        ]
    );
    let list = index.page(Some(top[0].id), 8, 1).expect("list").0[0].clone();
    assert_eq!(list.child_count, 2);
    let items = index.page(Some(list.id), 0, 10).expect("items").0;
    assert_eq!(
        items.iter().map(|row| row.index).collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!(items[1].kind, RowKind::Dictionary);
    assert_eq!(items[1].child_count, 0);
}

#[test]
fn a_dictionary_entry_spans_its_key_and_value() {
    let index = plist(INFO);
    let root = index.page(None, 0, 1).expect("root").0[0].id;
    let count = index.page(Some(root), 1, 1).expect("count").0[0].clone();
    assert_eq!(
        &INFO[count.start..count.end],
        "<key>Count</key> <integer>-42</integer>"
    );
}

#[test]
fn an_invalid_property_list_names_its_first_problem() {
    let text = "<plist><dict><key>a</key><integer>x</integer></dict></plist>";
    let Err(Unavailable::Problem(problem)) =
        StructureIndex::build(StructureKind::Plist, text.into())
    else {
        panic!("expected a problem");
    };
    assert_eq!(&text[problem.offset..=problem.offset], "x");
}

const PAGE: &str = "<?xml version=\"1.0\"?>\n\
<!DOCTYPE page [<!ENTITY brand \"Nulis\">]>\n\
<!-- top -->\n\
<ns:page xmlns:ns=\"urn:x\" title='Tom &amp; &quot;Jerry&quot;' lang=\"en\">\n\
  <title>Fish &#38; &#x26; chips</title>\n\
  <empty/>\n\
  <brand>&brand;</brand>\n\
  <p>a <b>c</b> d</p>\n\
  <code><![CDATA[x < y]]></code>\n\
  <?render fast?>\n\
  <pre xml:space=\"preserve\">  two  spaces  </pre>\n\
</ns:page>\n";

#[test]
fn xml_rows_are_elements_attributes_and_read_only_markup() {
    let index = xml(PAGE);
    assert_eq!(
        rows(&index, None),
        vec![
            (RowKind::Instruction, s("xml"), s(" version=\"1.0\"")),
            (
                RowKind::Doctype,
                None,
                s("<!DOCTYPE page [<!ENTITY brand \"Nulis\">]>")
            ),
            (RowKind::Comment, None, s(" top ")),
            (RowKind::Element, s("ns:page"), None),
        ]
    );
    let page = index.page(None, 3, 1).expect("page").0[0].id;
    let children = index.page(Some(page), 0, 50).expect("children").0;
    let summary: Vec<_> = children
        .iter()
        .map(|row| (row.kind, row.key.clone(), row.value.clone(), row.read_only))
        .collect();
    assert_eq!(
        summary,
        vec![
            (RowKind::Attribute, s("xmlns:ns"), s("urn:x"), false),
            (RowKind::Attribute, s("title"), s("Tom & \"Jerry\""), false),
            (RowKind::Attribute, s("lang"), s("en"), false),
            (RowKind::Element, s("title"), s("Fish & & chips"), false),
            (RowKind::Element, s("empty"), None, false),
            // A custom entity is shown as written and cannot be edited.
            (RowKind::Element, s("brand"), s("&brand;"), true),
            // Mixed content is read-only.
            (RowKind::Element, s("p"), None, true),
            (RowKind::Element, s("code"), None, false),
            (RowKind::Instruction, s("render"), s(" fast"), true),
            (RowKind::Element, s("pre"), s("  two  spaces  "), false),
        ]
    );
    let p = children[6].id;
    assert_eq!(
        rows(&index, Some(p)),
        vec![
            (RowKind::Text, None, s("a")),
            (RowKind::Element, s("b"), s("c")),
            (RowKind::Text, None, s("d")),
        ]
    );
    assert_eq!(
        rows(&index, Some(children[7].id)),
        vec![(RowKind::CData, None, s("x < y"))]
    );
    assert!(children[9].preserve);
}

#[test]
fn locate_finds_the_innermost_row_at_an_offset() {
    let index = xml(PAGE);
    let offset = PAGE.find("chips").expect("chips");
    let id = index.locate(offset).expect("row");
    assert_eq!(index.row_by_id(id).expect("row").key, s("title"));
    let attribute = PAGE.find("Jerry").expect("attribute");
    assert_eq!(
        index
            .row_by_id(index.locate(attribute).expect("row"))
            .expect("row")
            .key,
        s("title")
    );
    assert_eq!(
        index
            .row_by_id(index.locate(attribute).expect("row"))
            .expect("row")
            .kind,
        RowKind::Attribute
    );
    // Between rows, the containing element.
    let between = PAGE.find("<empty/>").expect("gap") - 1;
    assert_eq!(
        index
            .row_by_id(index.locate(between).expect("row"))
            .expect("row")
            .key,
        s("ns:page")
    );
    assert_eq!(
        index
            .locate(0)
            .map(|id| index.row_by_id(id).expect("row").kind),
        Some(RowKind::Instruction)
    );
}

#[test]
fn a_path_finds_a_dictionary_entry_by_key_after_rows_above_it_move() {
    let before = plist("<plist><dict><key>a</key><dict><key>x</key><true/></dict><key>b</key><array><string>1</string></array></dict></plist>");
    let root = before.page(None, 0, 1).expect("root").0[0].id;
    let b = before.page(Some(root), 1, 1).expect("b").0[0].id;
    let path = before.path(b);
    // `a` is deleted above `b`, and a new key is added after it.
    let after = plist("<plist><dict><key>b</key><array><string>1</string></array><key>c</key><false/></dict></plist>");
    let found = after.resolve(&path).expect("b again");
    assert_eq!(after.row_by_id(found).expect("row").key, s("b"));
    // An array item's position is trusted only while its array is the same length.
    let item = before.page(Some(b), 0, 1).expect("item").0[0].id;
    let item_path = before.path(item);
    assert!(after.resolve(&item_path).is_some());
    let longer = plist("<plist><dict><key>b</key><array><string>0</string><string>1</string></array></dict></plist>");
    assert_eq!(longer.resolve(&item_path), None);
}

#[test]
fn an_element_path_needs_the_same_name_and_sibling_count() {
    let before = xml("<a><b/><c/></a>");
    let c = before.page(Some(0), 1, 1).expect("c").0[0].id;
    let path = before.path(c);
    assert!(xml("<a><b/><c x='1'/></a>").resolve(&path).is_some());
    assert_eq!(xml("<a><c/></a>").resolve(&path), None);
    assert_eq!(xml("<a><b/><d/></a>").resolve(&path), None);
}

#[test]
fn the_filter_keeps_ancestors_and_reports_when_it_stops() {
    let index = plist("<plist><dict><key>outer</key><dict><key>needle</key><string>x</string><key>other</key><string>y</string></dict><key>z</key><string>NEEDLE too</string></dict></plist>");
    let (rows, matched, truncated) = index.filter("needle");
    assert_eq!(matched.len(), 2);
    assert!(!truncated);
    let keys: Vec<_> = rows.iter().map(|row| row.key.clone()).collect();
    assert_eq!(keys, vec![None, s("outer"), s("needle"), s("z")]);

    let mut wide = String::from("<plist><array>");
    for _ in 0..MAX_FILTER_MATCHES + 5 {
        wide.push_str("<string>hit</string>");
    }
    wide.push_str("</array></plist>");
    let (_, matched, truncated) = plist(&wide).filter("hit");
    assert_eq!(matched.len(), MAX_FILTER_MATCHES);
    assert!(truncated);
}

#[test]
fn very_deep_nesting_is_indexed_without_recursion_up_to_the_limit() {
    let depth = MAX_DEPTH;
    let text = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    let index = xml(&text);
    assert_eq!(index.row_count(), depth);
    let deepest = index.locate(depth * 3).expect("deepest");
    assert_eq!(index.ancestry(deepest).len(), depth);

    let too_deep = format!("{}{}", "<a>".repeat(depth + 2), "</a>".repeat(depth + 2));
    assert!(matches!(
        StructureIndex::build(StructureKind::Xml, too_deep),
        Err(Unavailable::Limit(message)) if message.contains("1,000 levels")
    ));
}

#[test]
fn a_document_past_the_row_limit_is_refused_and_one_at_it_is_not() {
    let document = |count: usize| format!("<r>{}</r>", "<a/>".repeat(count));
    // The root element is a row too.
    let at_limit =
        StructureIndex::build(StructureKind::Xml, document(MAX_ROWS - 1)).expect("at the limit");
    assert_eq!(at_limit.row_count(), MAX_ROWS);
    match StructureIndex::build(StructureKind::Xml, document(MAX_ROWS)) {
        Err(Unavailable::Limit(message)) => {
            assert_eq!(message, "Tree shows documents of up to 1,000,000 rows");
        }
        other => panic!(
            "expected the row limit, got {:?}",
            other.map(|index| index.row_count())
        ),
    }
}

#[test]
fn a_very_wide_array_is_paged() {
    let mut text = String::from("<plist><array>");
    for item in 0..1_234 {
        let _ = write!(text, "<integer>{item}</integer>");
    }
    text.push_str("</array></plist>");
    let index = plist(&text);
    let array = index.page(None, 0, 1).expect("array").0[0].id;
    let (page, total) = index.page(Some(array), 1_000, 10_000).expect("page");
    assert_eq!(total, 1_234);
    assert_eq!(page.len(), 234);
    assert_eq!(page[0].index, 1_000);
    assert_eq!(page[0].value, s("1000"));
    let (first, _) = index.page(Some(array), 0, 10_000).expect("first");
    assert_eq!(first.len(), MAX_PAGE_ROWS);
}

#[test]
fn long_values_are_shortened_for_display() {
    let long = "x".repeat(MAX_SHOWN_CHARS + 10);
    let index = plist(&format!("<plist><string>{long}</string></plist>"));
    let row = index.page(None, 0, 1).expect("row").0[0].clone();
    assert!(row.value_truncated);
    // Only the value's own characters: the interface adds the one ellipsis.
    assert_eq!(row.value.expect("value"), "x".repeat(MAX_SHOWN_CHARS));
}

#[test]
fn entities_decode_except_custom_ones() {
    assert_eq!(
        decode_entities("a &lt; &#65;&#x42; &unknown; &"),
        ("a < AB &unknown; &".to_owned(), true)
    );
    assert_eq!(decode_entities("plain"), ("plain".to_owned(), false));
    assert!(!has_custom_entity("&amp;&#1;"));
}

#[test]
fn copy_path_names_a_row_the_usual_way_for_its_kind() {
    let index = plist("<plist><dict><key>a/b~c</key><array><string>x</string><string>y</string></array></dict></plist>");
    let root = index.page(None, 0, 1).expect("root").0[0].id;
    let array = index.page(Some(root), 0, 1).expect("array").0[0].id;
    let item = index.page(Some(array), 1, 1).expect("item").0[0].id;
    assert_eq!(index.path_text(root).as_deref(), Some("/"));
    assert_eq!(index.path_text(item).as_deref(), Some("/a~1b~0c/1"));
    assert_eq!(index.full_value(item, 10), Some(Ok("y".to_owned())));
    assert_eq!(index.full_value(item, 0), Some(Err(1)));

    let index = xml("<page><t>1</t><t lang='en'>2</t><!-- c --><u/></page>");
    let page = index.page(None, 0, 1).expect("page").0[0].id;
    let children = index.page(Some(page), 0, 10).expect("children").0;
    let second = children[1].id;
    let lang = index.page(Some(second), 0, 1).expect("lang").0[0].id;
    assert_eq!(
        index.path_text(children[0].id).as_deref(),
        Some("/page/t[1]")
    );
    assert_eq!(index.path_text(lang).as_deref(), Some("/page/t[2]/@lang"));
    assert_eq!(
        index.path_text(children[2].id).as_deref(),
        Some("/page/comment()")
    );
    assert_eq!(index.path_text(children[3].id).as_deref(), Some("/page/u"));
}

#[test]
#[ignore = "measurement; run on demand with --release"]
fn kept_index_size() {
    let mut text = String::from("<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<array>\n");
    let mut item = 0;
    while text.len() < 8 * 1024 * 1024 - 64 * 1024 {
        let _ = write!(text, "\t<dict>\n\t\t<key>Name</key>\n\t\t<string>Item {item} &amp; more</string>\n\t\t<key>Count</key>\n\t\t<integer>{item}</integer>\n\t\t<key>On</key>\n\t\t<true/>\n\t\t<key>Tags</key>\n\t\t<array><string>a</string><string>b</string></array>\n\t</dict>\n");
        item += 1;
    }
    text.push_str("</array>\n</plist>\n");
    let length = text.len();
    let tokens = crate::format_tools::tokenize_xml(&text)
        .expect("tokens")
        .len();
    let index = plist(&text);
    eprintln!(
        "text {length} B, {} rows, tables {} B, node {} B, token {} B x {tokens}",
        index.row_count(),
        index.table_bytes(),
        std::mem::size_of::<Node>(),
        std::mem::size_of::<crate::format_tools::XmlToken<'_>>(),
    );
}

#[test]
fn spans_are_stored_compactly_and_never_wrap() {
    assert_eq!(std::mem::size_of::<Node>(), 52);
    let fits = Span::new((7, 9)).expect("fits");
    assert_eq!(fits.pair(), (7, 9));
    let too_far = usize::try_from(u64::from(u32::MAX) + 1).expect("64-bit target");
    assert!(matches!(
        Span::new((0, too_far)),
        Err(Unavailable::Limit(_))
    ));
}
