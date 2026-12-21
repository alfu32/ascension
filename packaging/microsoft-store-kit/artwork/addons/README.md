# Tip add-ons: icons and descriptions

Three consumable tip add-ons for the Microsoft Store (task 250). They unlock nothing. Icons are
authored as SVG in the style of the Store logo (dark panel, gold frame). One, two or three
diamonds mark the size of the tip. The 300 × 300 PNGs are rendered from the SVGs.

| Add-on | Icon | Description (≤ 200 characters) |
| --- | --- | --- |
| Buy me a coffee | `addon-coffee-300x300.png` | A small tip to thank me for Ascension. You get nothing in return: no items, no features, no advantage in play. Only the pleasure of supporting my work on the game. |
| Buy me lunch | `addon-lunch-300x300.png` | A tip worth a lunch, to thank me for Ascension. You get nothing in return: no items, no features, no advantage in play. Only the pleasure of supporting my work on the game. |
| Buy me dinner | `addon-dinner-300x300.png` | A generous tip worth a dinner. You get nothing in return: no items, no features, no advantage in play. Only the pleasure of supporting my work on Ascension. |

Render again after editing an SVG (any SVG renderer; cairosvg was used):

```sh
python3 -c "import cairosvg,sys; cairosvg.svg2png(url=sys.argv[1], write_to=sys.argv[2], output_width=300, output_height=300)" addon-coffee.svg addon-coffee-300x300.png
```
