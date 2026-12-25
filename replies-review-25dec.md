# Replies to #22084's 13 threads (coderabbitai, 25 Dec 13:21Z). DRAFT: post only after the push and the dispatcher's OK
SHA = the pushed commit. The maintainer (bherbruck, comment 8073130703) wants a fix or a reason in each. His own comment gets one reply, whose text is with Cam: not here.

1. 5055251566, rounding allowance: Right. The allowance is now what the arithmetic can lose, at most a thousandth of a step, however long the length is. The 100.01 cm case with 8 decimals is in `a_second_unit_rounds_a_tolerance_inward`. SHA
2. 5055251572, printed value: Right. The limits now come from the printed numbers, a fraction of an inch and the deviations too. 25.44 mm printed 25.4 ±0.1 gives [1.003/0.997 in]; it is in `a_second_unit_rounds_a_tolerance_inward`, and a second test reads 20,000 cases off the printed text. SHA
3. 5055251575, Computer date format: Right. Only a template saved before drawings had date formats changes to ISO; a chosen Computer stays. SHA
4. 5055251583, unknown messages: Right. The word prints the text its file has for it, and goes back into the file as it came. SHA
5. 5055251591, positional fields: Right. The value as it was written is saved with the places, and they are only used when it hasn't changed. SHA
6. 5055251596, displayed table: Right. The check now reads the rows, columns and typed-over cells the sheet shows. SHA
7. 5055251600, material-only list: Right, fixed with 5055251596. A material typed for the part counts; its missing mass is still found when the list shows masses. SHA
8. 5055251611, scene reuse: Right. The block's text is compared whole now, so the hint under an empty date follows "Dates as". The test changes it on a new sheet with no revision. SHA
9. 5055251614, explicit "Default": Right. A material typed for the part stays, whatever it says. SHA
10. 5055251620, Compact: Both menus offer it to every sheet again, under its size, 180 × 49 mm, as the new block is the smaller one. The description says so now. SHA
11. 5055251627, English fallbacks: Right, and that exception is gone. The words printed on paper are left out of this screen check instead, as they follow the drawing's language. Your Russian ASSEMBLY case is in the test. SHA
12. 5055251635, New Drawing File: Right. It takes the app's language now, as the other two ways to start a drawing do. SHA
13. 5055251644, open revision window: Right. The window's day is written again in the new format; a text that is no day stays as typed. SHA
