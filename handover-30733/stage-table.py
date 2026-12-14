"""x11, x12 (14 Dec, #30733): probe 11's and probe 12's per-frame stage lines as tables (probe 12 keeps the tags). Each frame prints `PROBE11 U ...` (the app's stages,
in ms) then `PROBE11 E ...` (eframe's: update, tessellate, paint, vsync). Frames are grouped by the phase the capture
script set; a drag phase keeps only the frames that painted a dragged object (flag drag_*). For each stage: median,
p90 and max over the phase's frames, and the first drag frame of each drag phase (the pick-up) in full.
A dimension drag (x12 `dims`, flags drag_dim_moved / drag_dim_rest) also gets its moved and resting frames apart.
usage: python -I stage-table.py <stderr.log> [label]"""
import statistics
import sys
from collections import defaultdict
from pathlib import Path

log, label = Path(sys.argv[1]), (sys.argv[2] if len(sys.argv) > 2 else Path(sys.argv[1]).stem)
frames, pending = [], None
for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
    if line.startswith("PROBE11 U "):
        # A frame whose eframe line never came (x11b: the build printed none) is kept with the app's stages alone.
        if pending is not None:
            frames.append(pending)
        fields = dict(part.split("=", 1) for part in line[len("PROBE11 U "):].split() if "=" in part)
        pending = {"phase": fields.pop("phase"), "flags": fields.pop("flags"), "n": fields.pop("n"), "stages": defaultdict(float)}
        for name, ms in fields.items():
            pending["stages"][name] += float(ms)
    elif line.startswith("PROBE11 E ") and pending is not None:
        for part in line[len("PROBE11 E "):].split():
            name, value = part.split("=", 1)
            pending["stages"]["E_" + name] = float(value)
        frames.append(pending)
        pending = None
if pending is not None:
    frames.append(pending)

# The app's update less what its own laps account for: egui's end of pass, layout and whatever runs outside them.
for f in frames:
    s = f["stages"]
    if "E_update" in s:
        s["update_unlapped"] = s["E_update"] - s.get("logic", 0.0) - sum(s.get(k, 0.0) for k in ("ui_pre", "ui_text_input", "cad_ui", "ui_after_cad", "ui_post"))
        s["frame_total"] = s.get("E_prep", 0.0) + s["E_update"] + s.get("E_tess", 0.0) + s.get("E_paint", 0.0)

ORDER = ["frame_total", "E_prep", "E_update", "logic", "ui_pre", "ui_text_input", "cad_ui", "workspace", "ws_pre", "ws_preview", "ws_page",
         "sheet_probe_files", "sheet_scene",
         # x12 dimension drag: scene_for_frame's three steps (and the engine's parts of them), the hit tests that pick
         # who takes the pointer, the marks rebuilt; marks_rebuilt and ink_fresh are counts, not ms. In a drag frame the
         # nav line doesn't run, so sheet_scene and sheet_nav are missing and sheet_marks_cache holds all of these.
         "sc_extract_first", "eng_sheet_text", "sc_jobs_tick", "eng_dim_redraw", "sc_extract_second", "eng_assemble", "owns_drag",
         "sheet_nav", "sheet_marks_cache", "marks_build", "marks_rebuilt", "sheet_paper", "sheet_paint", "ink_fresh", "picture_draw", "sheet_tools_hit",
         # x12: sheet_tools_hit's laps (t_*, the drag tool's vt_* inside t_view_tools), then sheet_lit's (lit_*, and
         # paint_lit's pl_* inside lit_paint_lit; pl_n_* and lit_n_objects are counts, not ms).
         "t_hover_pos", "t_placement", "t_detail", "t_break", "t_note", "t_parts_list", "t_gdt", "t_annotation_hit",
         "t_dimension", "t_dimension_dblclick", "t_placing_any", "t_view_tools", "vt_drag_start", "vt_region", "vt_drag_to",
         # x12: inside vt_drag_to for a dimension drag, the move run each frame (its engine parts) and the undo trim;
         # dd_moved is a count.
         "dd_move_cmd", "eng_text_read", "eng_text_alone", "eng_text_drag", "eng_edit_drawing", "dd_undo_trim", "dd_moved",
         "vt_drag_preview", "t_box_select", "t_hover_hit", "t_right_click", "t_double_click", "t_title_cell", "t_sheet_editor",
         "sheet_lit", "lit_view_states", "lit_selected", "lit_build", "lit_n_objects", "lit_paint_lit", "pl_lines", "pl_fills",
         "pl_loop_end", "pl_extend", "pl_n_lines", "pl_n_fills", "pl_n_shapes", "sheet_rest", "sheet_inspect_json", "sheet_toasts", "ws_between", "ws_status_bar", "ws_ribbon", "ws_panels",
         "ws_drawing_chrome", "ws_tool_cards", "ui_after_cad", "ui_post", "update_unlapped", "E_tess", "E_paint", "E_vsync", "E_shapes", "E_prims"]


def table(name, group):
    print(f"STAGES {label} {name}: {len(group)} frames")
    if not group:
        return
    names = [k for k in ORDER if any(k in f["stages"] for f in group)] + sorted({k for f in group for k in f["stages"]} - set(ORDER))
    for k in names:
        vals = sorted(f["stages"].get(k, 0.0) for f in group)
        p90 = vals[int(0.9 * (len(vals) - 1))]
        print(f"  {k:<20} median {statistics.median(vals):9.3f}  p90 {p90:9.3f}  max {vals[-1]:9.3f}")


by_phase = defaultdict(list)
for f in frames:
    by_phase[f["phase"]].append(f)
for name in ("still", "held", "drag"):
    group = by_phase.get(name, [])
    if name in ("held", "drag"):
        dragged = [f for f in group if "drag_" in f["flags"]]
        if dragged:
            first = dragged[0]
            print(f"PICKUP {label} {name}: frame n={first['n']} flags={first['flags']}")
            for k in [k for k in ORDER if k in first["stages"]] + sorted(set(first["stages"]) - set(ORDER)):
                print(f"  {k:<20} {first['stages'][k]:9.3f}")
            group = dragged[1:]
    table(name, group)
    # x12: a dimension drag's frames apart, those whose drag_to moved the dimension and those resting. A frame after a
    # move pays the new scene, so the first resting frame of a held drag is the rested table's max.
    if any("drag_dim" in f["flags"] for f in group):
        table(f"{name} moved", [f for f in group if "drag_dim_moved" in f["flags"]])
        table(f"{name} rested", [f for f in group if "drag_dim_rest" in f["flags"]])
print(f"FRAMES {label}: {len(frames)} paired; phases {dict((k, len(v)) for k, v in by_phase.items())}")
