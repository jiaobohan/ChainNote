use super::*;
use chainnote::core::markdown;
use chainnote::core::wysiwyg::WysiwygLayout;

#[test]
fn shared_analysis_cache_advances_through_local_edits() {
    let source = "# Title\n\nbody **bold** text\n\ntail\n";
    let doc = markdown::parse(source);
    let mut layout = WysiwygLayout::build(source, &doc);
    let cache = AnalysisCache::from_doc(&doc);
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        FolderTree::default(),
        None,
    );
    shared.store_analysis_cache((1, 0), cache);
    assert_eq!(
        shared.analysis_cache_analysis((1, 0)),
        Some(analysis::analyze_source(source))
    );

    let at = source.find("bold").unwrap();
    let window = layout.analysis_edit_window(&(at..at), "*");
    layout.apply_local_edit(at..at, "*").expect("local edit");
    let edited = source.replacen("bold", "*bold", 1);
    assert!(shared.update_analysis_cache_after_edit((1, 0), (1, 1), window));
    assert_eq!(
        shared.analysis_cache_analysis((1, 1)),
        Some(analysis::analyze_source(&edited))
    );

    // A mismatched revision drops the cache instead of serving stale data.
    assert!(!shared.update_analysis_cache_after_edit((1, 0), (1, 2), None));
    assert_eq!(shared.analysis_cache_analysis((1, 1)), None);
}
