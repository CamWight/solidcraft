# The 16 cells of the 170 x 45 mm block: who writes the value, and does it follow the drawing's language (23 Dec 2026)

Read in the code of #22084 (241d648fab). "Follows" means a drawing whose language is changed prints it in the new one.

| Cell | Who writes the value | Follows today | Should it |
|---|---|---|---|
| Title | The user: the model's name. SolidCraft while nobody named it ("Untitled") | The default name does, a given one stays | As it is |
| Reference | The user: the file's name | Stays | Stays |
| Document type | SolidCraft (the templates), or the user | SolidCraft's words do | As it is |
| Created by, Approved by | The user, in the revision table | Stay | Stay |
| Date of issue | The user types it, SolidCraft writes it in the drawing's date format | Follows the date format, not the language | As it is: a standard sets the format |
| The date's grey format line | SolidCraft | The same letters everywhere: YYYY-MM-DD | As it is. ISO 8601's letters; German firms also write JJJJ-MM-TT |
| Lang. | SolidCraft: the drawing's language | **Follows:** EN, AR | As it is. The "en-GB" in the pictures was text I had typed there |
| Sheet | SolidCraft: 1/1 | No words in it | As it is |
| Scale | SolidCraft: 1:2.5 | No words; its decimal mark follows the drafting profile | As it is |
| Dimensions in | SolidCraft: mm, in | A symbol, the same everywhere | As it is |
| Mass | SolidCraft: 0.21 kg | A symbol; its decimal mark follows the drafting profile | As it is |
| Material, from our library | SolidCraft: 13 names and "Default" | **Yes, new in #22084** | Yes |
| Material, one's own | The user | Stays | Stays |
| Finish, from our list | SolidCraft: 9 finishes, saved in the language SolidCraft showed when it was picked | **Yes, new in #22084** | Yes |
| Finish, typed | The user | Stays | Stays |
| Legal owner | The user | Stays | Stays |
| General tolerances | SolidCraft (the templates), or the user | SolidCraft's words do, with the profile's decimal mark | As it is |
| Projection | SolidCraft: a symbol | No words in it | As it is |

- **Material:** the names are saved in the design in English and never change there; only what the paper prints would. No user material can have one of these names, as the library's always wins. A drawing saved before #22084 keeps English until its language or profile is set, by the rule that is there already.
- **The rule, for both:** the whole text, exactly one of SolidCraft's names, prints in the drawing's language, in the title block, the parts list and notes. "Anodised 15 µm, black" stays as typed. "Steel" typed by hand follows too.
- **No native check** on any new word. These stay English where I wasn't sure: Nylon in Hebrew and Turkish (it also means a plastic bag there); Titanium, Cast Iron, Polycarbonate and Oak in Lao; Oak in Malay; all finishes in Lao; six finishes in Malay; "brushed" and "mill finish" in Hindi and Indonesian; "mill finish" in Finnish and Bulgarian.
- **"Default"** (no material chosen) prints as it did.

## Finishes wider than the 50 mm cell at 2.5 mm letters

The cell has room for 47.65 mm. Every material fits (the widest is 37.1 mm). Measured in the app's own lettering.

| Language | Finish and its width in mm |
|---|---|
| ar | مصقول بالفرشاة رقم 4، اتجاه الحبيبات على الطول (74.4) |
| bg | Шлифовано, #4, по дължината (52.2); Прахово боядисано, RAL 9016, гланц (63.3); Прахово боядисано, RAL 9005, мат (59.9) |
| ca | Pintura en pols, RAL 9016, brillant (55.1); Pintura en pols, RAL 9005, mat (50.5) |
| cs | Broušeno, č. 4, stopy podél délky (53.5); Bez povrchové úpravy (z válcovny) (56.3); Prášková barva, RAL 9016, lesk (51.9); Prášková barva, RAL 9005, mat (51.5) |
| da | Børstet, #4, sliberetning langs længden (63.2); Pulverlakeret, RAL 9016, blank (50.1) |
| de | Gebürstet, #4, Schliffrichtung längs (56.6); Pulverbeschichtet, RAL 9016, glänzend (63.6); Pulverbeschichtet, RAL 9005, matt (56.0) |
| en | Brushed, #4, grain along length (50.5); Powder coat, RAL 9016, gloss (48.9) |
| es | Cepillado, #4, grano en el sentido de la longitud (76.8); Pintura en polvo, RAL 9016, brillo (54.1); Pintura en polvo, RAL 9005, mate (54.5) |
| eu | Hauts-pintura, RAL 9016, distiratsua (58.6); Hauts-pintura, RAL 9005, matea (52.1) |
| fi | Harjattu, #4, hiontasuunta pituussuunnassa (69.9); Jauhemaalattu, RAL 9016, kiiltävä (55.1); Jauhemaalattu, RAL 9005, matta (53.1) |
| fr | Brossé, n° 4, grain dans le sens de la longueur (75.4); Peinture poudre, RAL 9016, brillante (58.8); Peinture poudre, RAL 9005, mate (54.1) |
| gl | Cepillado, #4, gran no sentido da lonxitude (68.9); Pintura en po, RAL 9016, brillo (49.5); Pintura en po, RAL 9005, mate (49.9) |
| he | צבע באבקה, RAL 9016, מבריק (48.3) |
| hi | पाउडर कोटिंग, RAL 9016, चमकदार (53.4) |
| hu | Szálcsiszolt, #4, hosszirányban (50.5) |
| id | Cat bubuk, RAL 9016, mengilap (51.5) |
| it | Spazzolato, #4, grana nel senso della lunghezza (78.2); Verniciatura a polvere, RAL 9016, lucida (65.0); Verniciatura a polvere, RAL 9005, opaca (65.4) |
| ja | ヘアライン（#4）、目の向きは長手方向 (66.1); ミルフィニッシュ（圧延のまま） (54.7); 粉体塗装、RAL 9005、つや消し (52.7) |
| ka | გახეხილი, #4, მარცვალი სიგრძის გასწვრივ (74.6); ფხვნილოვანი საღებავი, RAL 9016, პრიალა (74.0); ფხვნილოვანი საღებავი, RAL 9005, მქრქალი (76.1) |
| ko | 헤어라인 #4, 결 방향은 길이 방향 (54.9) |
| lv | Matēts, #4, švīkas pa garumu (47.7); Pulverkrāsojums, RAL 9016, spīdīgs (58.8); Pulverkrāsojums, RAL 9005, matēts (58.0) |
| ms | Salutan serbuk, RAL 9016, kilat (50.9); Salutan serbuk, RAL 9005, matt (51.5) |
| nb | Børstet, #4, sliperetning langs lengden (62.0); Pulverlakkert, RAL 9016, blank (49.9); Pulverlakkert, RAL 9005, matt (48.3) |
| nl | Geborsteld, #4, borstelrichting in de lengte (68.3); Poedercoating, RAL 9016, glanzend (58.4); Poedercoating, RAL 9005, mat (49.7) |
| pl | Szczotkowane, #4, wzdłuż długości (57.0); Malowanie proszkowe, RAL 9016, połysk (66.2); Malowanie proszkowe, RAL 9005, mat (62.0) |
| pt-BR | Escovado, #4, grão ao longo do comprimento (73.3); Pintura a pó, RAL 9016, brilhante (53.7); Pintura a pó, RAL 9005, fosco (48.5) |
| pt-PT | Escovado, #4, grão no sentido do comprimento (76.2); Pintura a pó, RAL 9016, brilhante (53.7); Pintura a pó, RAL 9005, mate (47.9) |
| ro | Vopsit electrostatic, RAL 9016, lucios (60.0); Vopsit electrostatic, RAL 9005, mat (56.8) |
| ru | Шлифовка № 4, риски вдоль детали (61.6); Поверхность без дополнительной отделки (72.2); Порошковая окраска, RAL 9016, глянцевая (72.9); Порошковая окраска, RAL 9005, матовая (69.5) |
| sr | Пластифицирано, RAL 9016, сјај (55.1); Пластифицирано, RAL 9005, мат (55.8) |
| sv | Pulverlackerad, RAL 9016, blank (52.9); Pulverlackerad, RAL 9005, matt (51.3) |
| tr | Fırçalanmış, #4, damar boyuna (50.3) |
| uk | Щіткування, #4, напрямок уздовж довжини (72.0); Поверхня після прокатування (50.1); Порошкове покриття, RAL 9016, глянцеве (70.8); Порошкове покриття, RAL 9005, матове (67.4) |
| vi | Chải xước #4, hướng vân dọc theo chiều dài (72.3); Bề mặt nguyên bản (mill finish) (49.9); Sơn tĩnh điện, RAL 9016, bóng (50.1) |
