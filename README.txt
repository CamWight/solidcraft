Hands-on checks for #19405 (Section View button) and #22861 (Renumber a parts list), run in the release app.
Standard library Python 3 only. Each script builds its own plain-shape design through the control channel, starts the
app with a fresh control token and its own settings folders, and writes log.txt, checklist.txt, screenshots and
export.svg to <out dir>.

Build each app (Windows, from a clone with the fork as a remote):
  git fetch <fork> check/19405-zapp check/22861-zapp
  git checkout <sha of check/19405-zapp>   # then again for check/22861-zapp, in its own folder or target dir
  cargo build --release -p solidcraft
  copy target/release/solidcraft.exe to a folder of its own (one per PR)

Run (one at a time, on a free port):
  python -I handson-19405.py <path to the #19405 solidcraft.exe> <out dir> 47219
  python -I handson-22861.py <path to the #22861 solidcraft.exe> <out dir> 47221

checklist.txt lists Cam's 8 items (ways in, life, input and fuzzing, context, neighbours, feel, output, agent
parity) as PASS / FAIL / n/a with evidence. A FAIL or a script error goes back to the sender with log.txt and
stderr-*.txt. Neither script has had a full run yet on these heads: a script error is a script bug to report, not a
result.
