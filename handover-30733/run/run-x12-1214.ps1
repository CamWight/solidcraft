# #30733 (x12), 14 Dec, LOCAL ONLY (dispatcher): the stages that hold the drag frame, split. Probe 12 = the PR's merged
# head 6d104df6ea (7aab2d1e3a + the texture commit 1264542776 + a merge of main 79fe2616c3 + two test commits), its own
# committed sheet page (the drag picture) + probe 11's stage laps + laps inside sheet_tools_hit (t_*, the drag tool's
# vt_*) and sheet_lit (lit_*, paint_lit's pl_*), and the PROBE11 E line from our own window runner (window-gpu
# runner.rs), which the app runs on instead of eframe (x11b printed no E line). One release build: it serves the timing
# and the "after" pictures (notes-push.md). SELENE, the parts list alone, at the fit zoom and at 100 %: still frames, one
# drag frame held at whole device pixels, the 120-step drag. Probe 8 (main's drag, built by x8) runs the same steps for
# the pixel diffs. Then stage tables and pixel diffs. ASCII only.
# 14 Dec merged head: the worktree is checked out at 6d104df6ea here (tree guard first) and put back on its branch in the
# finally block. Nothing is read from the light worktree (its uncommitted snap must not be built).
# 14 Dec, the dimension drag (dim-drag-notes.md): probe 12 also laps the dimension drag's path (the move run each frame,
# the dimension laid out again, the sheet assembled, the marks rebuilt; engine stages through drawing_scene::probe12),
# so it now writes dim_view.rs and three engine files too. After the table runs, four dimension runs on the probe exe
# (dim-lin-fit, dim-lin-z100, dim-dia-fit, dim-dia-z100: step `dims`, PERKIND_DIM lin or dia) and the same four on
# probe 8 as "before" (main-dim-*), frame_ms only. Stage tables for the probe exe's runs.
$d = 'A:\SolidCraft\solidcraft\.scratch\table-lag-30731\run'
$wt = 'A:\SolidCraft\solidcraft\.scratch\table-lag-30731-wt'
$tl = 'A:\SolidCraft\solidcraft\.scratch\table-lag-30731'
$head = '7a19bfdc055c3f0e58f3568b8272d1d9807f5a8d'
$branch = 'drawing-revision-table-lag-30731'
Set-Location $wt
"BEGIN $((Get-Date).ToUniversalTime().ToString('u')) HEAD $(git rev-parse --short HEAD) dirty $((git status --porcelain | Measure-Object).Count)"
# TREE GUARD: a worktree with local changes is left as it is (nothing checked out, nothing built).
if (@(git status --porcelain).Count -ne 0) { "  TREE GUARD: $wt has local changes: no checkout, no steps"; "END $((Get-Date).ToUniversalTime().ToString('u'))"; exit 0 }
# apps\solidcraft\src\lib.rs: main's 2a245f8696 moved the app out of main.rs (gone at the merged head).
$touched = @('crates\ui-egui\src\drawing_sheet_page.rs', 'crates\ui-egui\src\drawing_sheet_page\view_tools.rs', 'crates\ui-egui\src\lib.rs', 'crates\ui-egui\src\panel_runtime\app.rs', 'apps\solidcraft\src\lib.rs', 'crates\window-gpu\src\runner.rs',
    'crates\ui-egui\src\dim_view.rs', 'crates\engine\src\drawing_scene.rs', 'crates\engine\src\cmd\drawing_dimension.rs', 'crates\engine\src\cmd\drawing_object.rs')
$probeFile = Join-Path $wt 'crates\ui-egui\src\probe11.rs'
function Restore-ProbeFiles {
    # Only the touched files that differ from HEAD are checked out again, each with a fresh mtime so cargo rebuilds it.
    $changed = @(git diff --name-only -- $touched)
    if ($changed.Count) { git checkout -- $changed; foreach ($f in $changed) { (Get-Item (Join-Path $wt $f)).LastWriteTime = Get-Date } }
    Remove-Item $probeFile -Force -ErrorAction SilentlyContinue
}
try {
    git checkout -q --detach $head
    if (-not (git rev-parse HEAD).Trim().StartsWith('7a19bfdc05') -or @(git status --porcelain).Count -ne 0) {
        "  CHECKOUT FAILED: HEAD $(git rev-parse --short HEAD), $((git status --porcelain | Measure-Object).Count) changed: no steps"
    } else {
        "  CHECKED OUT $(git rev-parse --short HEAD) (detached)"
        $want = '7a19bfdc05'
        . 'A:\SolidCraft\solidcraft\.scratch\run-steps.ps1'
        Set-Location $wt
        # The sheet page's source is this worktree at the clean, checked-out head: committed content only.
        & python -I "$tl\probe12-make.py" $wt $wt
        $made = $LASTEXITCODE
        "  probe12-make: EXIT $made"
        $exe12 = "$d\solidcraft-probe12-stages.exe"
        $exe30733 = "$d\solidcraft-30733-7a19bfdc05-probe.exe"
        if ($made -eq 0) {
            foreach ($f in $touched + @('crates\ui-egui\src\probe11.rs')) { (Get-Item (Join-Path $wt $f)).LastWriteTime = Get-Date }
            Cargo 'x12-app' 'build --release --jobs 4 -p solidcraft'
            if (Test-StepPassed 'x12-app') {
                Copy-Item "$wt\target\release\solidcraft.exe" $exe12 -Force
                Copy-Item "$wt\target\release\solidcraft.exe" $exe30733 -Force
                "  copied: $exe12, $exe30733"
            }
        } else {
            "  MAKE FAILED: no build (the anchor is named above)"
        }
        Restore-ProbeFiles
        "  tree back: $((git status --porcelain | Measure-Object).Count) changed"
        $exe8 = "$d\solidcraft-probe8-f29aecf271.exe"
        $selene = "$wt\assets\render\selene\models\SELENE-functional.solidcraft"
        $shots = "$tl\shots"
        $port = 47561
        foreach ($run in @(@('pic-fit', $exe12, ''), @('main-fit', $exe8, ''), @('pic-z100', $exe12, '1.0'), @('main-z100', $exe8, '1.0'))) {
            if (-not (Test-Path $run[1])) { "  no app for $($run[0]): skipped"; continue }
            if ($run[2]) { $env:PERKIND_ZOOM = $run[2] } else { Remove-Item Env:PERKIND_ZOOM -ErrorAction SilentlyContinue }
            $env:PERKIND_STEPS = 'setup,ghost'
            . 'A:\SolidCraft\solidcraft\.scratch\game-gate.ps1'
            & python -I "$tl\tables-x11-1214.py" $run[1] "x12-$($run[0])" $shots $port $selene 2>&1 | Tee-Object -FilePath "$d\logs\x12-$($run[0]).log"
            "RESULT x12-$($run[0]) : EXIT $LASTEXITCODE"
            Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $run[1] } | ForEach-Object { "  closing the app left open: $($_.Id)"; Stop-Process -Id $_.Id -Force }
            Get-Content "$d\logs\x12-$($run[0]).log" | Select-String '^(ZOOM|FRAME|PHASE|GHOST|DRAG|KIND|STEP)' | ForEach-Object { "  $($_.Line)" }
            if ($run[1] -eq $exe12) { & python -I "$tl\stage-table.py" "$shots\x12-$($run[0])-stderr.log" "x12-$($run[0])" | Tee-Object -FilePath "$d\stages-x12-$($run[0]).txt" }
            $port += 2
        }
        Remove-Item Env:PERKIND_ZOOM, Env:PERKIND_STEPS -ErrorAction SilentlyContinue
        # The dimension drags: a length and a diameter dimension added on the base view, the one PERKIND_DIM names
        # dragged (still frames, one held drag frame, the 120-step drag). Probe 8 (main) runs the same as "before".
        $dimRuns = @(
            @('dim-lin-fit', $exe12, '', 'lin'), @('dim-lin-z100', $exe12, '1.0', 'lin'), @('dim-dia-fit', $exe12, '', 'dia'), @('dim-dia-z100', $exe12, '1.0', 'dia'),
            @('main-dim-lin-fit', $exe8, '', 'lin'), @('main-dim-lin-z100', $exe8, '1.0', 'lin'), @('main-dim-dia-fit', $exe8, '', 'dia'), @('main-dim-dia-z100', $exe8, '1.0', 'dia'))
        foreach ($run in $dimRuns) {
            if (-not (Test-Path $run[1])) { "  no app for $($run[0]): skipped"; continue }
            if ($run[2]) { $env:PERKIND_ZOOM = $run[2] } else { Remove-Item Env:PERKIND_ZOOM -ErrorAction SilentlyContinue }
            $env:PERKIND_STEPS = 'setup,dims'
            $env:PERKIND_DIM = $run[3]
            . 'A:\SolidCraft\solidcraft\.scratch\game-gate.ps1'
            & python -I "$tl\tables-x11-1214.py" $run[1] "x12-$($run[0])" $shots $port $selene 2>&1 | Tee-Object -FilePath "$d\logs\x12-$($run[0]).log"
            "RESULT x12-$($run[0]) : EXIT $LASTEXITCODE"
            Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $run[1] } | ForEach-Object { "  closing the app left open: $($_.Id)"; Stop-Process -Id $_.Id -Force }
            Get-Content "$d\logs\x12-$($run[0]).log" | Select-String '^(ZOOM|FRAME|PHASE|DIM|DRAG|KIND|UNDO|STEP)' | ForEach-Object { "  $($_.Line)" }
            if ($run[1] -eq $exe12) { & python -I "$tl\stage-table.py" "$shots\x12-$($run[0])-stderr.log" "x12-$($run[0])" | Tee-Object -FilePath "$d\stages-x12-$($run[0]).txt" }
            $port += 2
        }
        Remove-Item Env:PERKIND_ZOOM, Env:PERKIND_STEPS, Env:PERKIND_DIM -ErrorAction SilentlyContinue
        foreach ($z in 'fit', 'z100') {
            foreach ($s in 'still', 'ghost') {
                & python -I "$tl\png-diff.py" "$shots\x12-main-$z-$s.png" "$shots\x12-pic-$z-$s.png" 420 300 1500 840
                & python -I "$tl\png-diff.py" "$shots\x12-main-$z-$s.png" "$shots\x12-pic-$z-$s.png"
            }
        }
    }
} finally {
    # Always (a make failure, a failed step, the game gate's throw): the probe files cleaned, then back on the branch.
    Set-Location $wt
    Remove-Item Env:PERKIND_ZOOM, Env:PERKIND_STEPS, Env:PERKIND_DIM -ErrorAction SilentlyContinue
    Restore-ProbeFiles
    git checkout -q $branch
    "TREE at end: $((git status --porcelain | Measure-Object).Count) changed, HEAD $(git rev-parse --short HEAD), branch $(git branch --show-current)"
    "END $((Get-Date).ToUniversalTime().ToString('u'))"
}
