# Test lookup on the Kindle

1. Unzip `kindledex-kindle-test.zip` on the computer and connect the Kindle by
   USB. Copy the three books from the kit's `documents/` tree into the matching
   folders on the Kindle. For the individual downloads, copy both dictionaries to
   `documents/dictionaries/` if that folder exists. Otherwise use `documents/`.
   Copy `kindledex-test.mobi` to `documents/`. Eject the device.
2. Open **Kindledex – Probă de lectură**. This book has Romanian language metadata.
   Select **Kindledex RO–RO** as the Romanian dictionary in Settings or in the
   lookup window. On a button model, check **Change Primary Dictionary**.
3. Press and hold a word. On a button model, use the five-way control to place
   the cursor before the word. Check the heading and the meaning in the table.
4. Select **Kindledex RO–EN**. Repeat in the same passage. The headings should
   match the Romanian edition. The definitions should appear in English.

| Selected text | Expected heading | Meaning in this passage |
| --- | --- | --- |
| Copiii | copil | child |
| cărțile | carte | book |
| școlii | școală | school |
| Pot | putea | can, be able to |
| Văd | vedea | see |
| străzile | stradă | street |
| are | avea | have |

The last paragraph tests two words with several meanings. The English entry for
`lac` should include both *lake* and *varnish*. The English entry for `corn`
should include both *horn* and a pastry. Open the full entry if the popup ends
before the second meaning. Select *Lacuri* at the start of the sentence.
In the English edition it also names a river. The entry should include the
lowercase reading *lac* with the English meaning *lake*.

For a failed lookup, record the model and firmware, book title, selected text,
dictionary title, and first heading shown. If Romanian is absent from the
dictionary menu, record that result separately. [Kindle guides by model](https://digprjsurvey.amazon.com/csad/help/node/TWu2Lvnp7n9WEe5nXO)

## Rebuild the test book

After building the dictionaries, run the command below to create
`dist/kindledex-kindle-test.zip` with both dictionaries, the Romanian
reading sample, source credits, and licenses.

```sh
python device-test/build.py --compiler /path/to/kindling-cli
```

The build tools use GPL-3.0-or-later. The ZIP includes the dictionary
credits and license texts in `catalog/`. [Kindledex source code](https://github.com/mach-kernel/kindledex)
