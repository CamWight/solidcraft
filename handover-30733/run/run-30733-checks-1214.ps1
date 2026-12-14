# 14 Dec P0 (#30733): the checks on the push head 7a19bfdc05 (+ the kept highlights before a hover) (7aab2d1e3a + the texture commit + a merge of main 79fe2616c3 +
# two test commits + the kept highlight). In table-lag-30731-wt, checked out at the head and put back on its branch after:
# c0 (auto), the touched ui-egui and doc tests, 4 planted faults, a clean run, clippy, lists. Engine tests go to GMHW30.
# Lines and faults: .scratch\table-lag-30731\notes-push.md. ASCII.
$d = 'A:\SolidCraft\solidcraft\.scratch\table-lag-30731\run'
$wt = 'A:\SolidCraft\solidcraft\.scratch\table-lag-30731-wt'
$branch = 'drawing-revision-table-lag-30731'
Set-Location $wt
"BEGIN $((Get-Date).ToUniversalTime().ToString('u')) HEAD $(git rev-parse --short HEAD) dirty $((git status --porcelain | Measure-Object).Count)"
if (@(git status --porcelain).Count -ne 0) { "  TREE GUARD: changes in $wt, no steps"; "END"; exit 0 }
git checkout -q --detach 7a19bfdc055c3f0e58f3568b8272d1d9807f5a8d 2>&1 | Out-Null
$want = '7a19bfdc05'
. 'A:\SolidCraft\solidcraft\.scratch\run-steps.ps1'
$litT = 'a_lit_objects_marks_are_stroked_once_and_shown_again_each_frame'
$litAgainT = 'a_lit_highlight_is_stroked_again_for_a_zoom_another_selection_or_another_colour'
$hoverT = 'a_highlight_lit_again_after_a_hover_is_the_one_kept_before'
$boundT = 'the_highlights_kept_before_are_bounded_and_the_oldest_goes_first'
$picT = 'a_drag_picture_is_drawn_again_for_a_zoom_or_another_object_and_not_otherwise'
$stillT = 'a_drag_picture_leaves_the_still_sheets_meshes_as_they_were'
$sheet = 'test --profile ci --jobs 4 -p solidcraft-ui-egui --lib -- drawing_sheet_page::tests:: dim_view::tests::'
$focus = "test --profile ci --jobs 4 -p solidcraft-ui-egui --lib -- drawing_sheet_page::tests::$litT drawing_sheet_page::tests::$litAgainT drawing_sheet_page::tests::$picT drawing_sheet_page::tests::$stillT drawing_sheet_page::tests::a_dragged_object_is_painted_as_one_picture_when_it_fits drawing_sheet_page::tests::$hoverT drawing_sheet_page::tests::$boundT"
$doc = 'test --profile ci --jobs 4 -p solidcraft-doc --lib -- drawing_tests::a_design_differs_only_in_its_drawings_when_nothing_else_changed appearance:: render_settings:: metadata:: bom_tests:: tests::shared_records_in_feature_import_wire_format_digest_and_ptr_eq'
$page = 'crates\ui-egui\src\drawing_sheet_page.rs'
try {
    Set-Location $wt
    Cargo 'lag-t-sheet' $sheet -Expect $litT, $litAgainT, $picT, $stillT, $hoverT, $boundT
    Cargo 'lag-t-doc' $doc
    Plant 'lag-f1-drawn-every-frame' $page '        if ink.picture.as_ref().is_none_or(|picture| !holds(picture.origin, picture.size, needed)) {' '        if true {' $focus -Expect $picT
    Plant 'lag-f2-kept-for-any-object' $page '            only: only.map(|only| (only.owners.to_vec(), only.labels.to_vec())),' '            only: None,' $focus -Expect $picT
    Plant 'lag-L1-stroked-every-frame' $page '        self.paint_kept(&mut kept, painter, at, visible, [accent; 5], ppp, Some(only), false, KeptAs::Shapes);' '        { *kept = None; self.paint_kept(&mut kept, painter, at, visible, [accent; 5], ppp, Some(only), false, KeptAs::Shapes); }' $focus -Expect $litT
    Plant 'lag-T1-nothing-kept-before' $page '    before.extend(current.take().filter(|ink| ink.key.looks_like(key)));' '    drop(current.take());' $focus -Expect $hoverT
    Cargo 'lag-clean' $focus -Expect $litT, $litAgainT, $picT, $stillT, $hoverT, $boundT
    Cargo 'lag-clippy' 'clippy --profile ci --jobs 4 -p solidcraft-ui-egui -p solidcraft-doc --all-targets --locked -- -D warnings'
    Cargo 'lag-lists' 'xtask lists'
} finally {
    Set-Location $wt
    git checkout -q -- . 2>&1 | Out-Null
    git checkout -q $branch 2>&1 | Out-Null
    "  worktree back at $("$(git rev-parse --short=10 HEAD)".Trim()) [$("$(git branch --show-current)".Trim())] dirty $(@(git status --porcelain).Count)"
}
"END $((Get-Date).ToUniversalTime().ToString('u'))"
