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
| Material, from our library | SolidCraft: 13 names and "Default" | **No: always English** | **Yes** |
| Material, one's own | The user | Stays | Stays |
| Finish | The user. The list only fills the box, in the language SolidCraft shows then | Stays as picked | Stays, see below |
| Legal owner | The user | Stays | Stays |
| General tolerances | SolidCraft (the templates), or the user | SolidCraft's words do, with the profile's decimal mark | As it is |
| Projection | SolidCraft: a symbol | No words in it | As it is |

- **Material:** the names are saved in the design in English and never change there; only what the paper prints would. No user material can have one of these names, as the library's always wins. A drawing saved before #22084 keeps English until its language or profile is set, by the rule that is there already.
- **Of the 13 names,** 5 have translations today (Steel, Stainless Steel, Brass, Copper, Oak), made for the appearances. 8 have none (Aluminum, Titanium, Cast Iron, ABS Plastic, PLA, Nylon, Polycarbonate, Glass), nor has "Default" as a material.
- **Finish:** what's picked is saved as plain text. Reading it back as "one of ours" would change text someone may have typed, so it stays.
