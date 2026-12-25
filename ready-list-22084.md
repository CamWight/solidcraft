# #22084 ready list (25 Dec 2026, 12:00Z)

Head on the work branch: edd83c1691c4cb8916275d89808eaf9ebb38f7f8 (merge of main 757210624b, after release 0.72.0). After the email swap: e370b5e2ab45ce7d4055d8a6b13844100f9d20b9, the same tree. The PR still shows 9d5e27110b.

| What | State | Tested on | Detail |
|---|---|---|---|
| Merge with main | PASS | c2b3157880 | Two conflicts, solved; in review.md |
| Compile check with tests, eight crates | PASS | c2b3157880 | The engine again on edd83c1691 |
| Engine tests | PASS | edd83c1691 | 2,671 passed, 0 failed. One of ours failed on c2b3157880 and was corrected: main's #39624 changed Save As |
| Other tests | PASS | c2b3157880 | 4,184 passed, 0 failed: kernel geometry 626, geometry 487, sketch 992, interface text 25, paper export 118, documents 745, engine integration 155, window 1,036 |
| Lint, eight crates | PASS | c2b3157880 | The engine again on edd83c1691 |
| ⌀ in Arabic and Japanese PDFs | PASS | edd83c1691 | ⌀14.00 ±0.10 reads right in both |
| Table headings in English | PASS | edd83c1691 | Parts list and revision table |
| Drawing's language with the command-line program | LIMIT | edd83c1691 | It prints English words in every language; the PR text says so |
| Lost and changed tests | PASS | c2b3157880 | Main's 11 are replaced on purpose and named in the text |
| Quick repository checks | PASS but one | c2b3157880 | `icons` is red on this PC only; we change no icon file |
| Releases 0.69.2 and 0.70.0 | PASS | 3a6f86e0ed | 21 of 21 each, with that head's command-line program |
| Releases 0.71.0 and 0.72.0 | NOT RUN | | Not on this PC |
| App rows, through the control channel | PASS | 3a6f86e0ed | 21 of 21. No new app after that (dispatcher) |
| Languages en-US, en-GB, de, ja, zh, ar, hi in the app | PASS | 271415243b | de, ar and zh again on 3a6f86e0ed |
| Planted faults | PASS | | Done earlier; not repeated |
| PR text | READY | | Limit of the command-line program added; 0.72; app checks from before the last merge |
| Maintainer's yes to the changed defaults | OPEN | | Asked 24 Dec 10:56Z, no answer |
| Email swap | DONE, not pushed to the PR | e370b5e2ab | Same tree 5cd5b8f6e7 before and after; 104 commits; 0 of ours with another address than the private one; none in messages or added lines |
| Push of the PR branch, then ready | WAITS | | The dispatcher's OK |
