# Task 249: "Buy me a coffee" button in the launcher

Owner, issue #248 (2026-12-18, verbatim): "integrate buy me a coffee: button: (visible all the
time, top-left, in the title bar, aligned right, right before the window minimise, restore, close
buttons) that pops up the qr code ... "☕Buy Me a Coffee" also add the clickable link that opens
the web page https://buymeacoffee.com/alfu32".

Owner's answers in chat (2026-12-19):
- **Launcher only.** Every Ascension window uses the desktop's own title bar, and a program
  cannot add a button inside it, so the button goes in the launcher's own header, at its top
  right, as close as possible under the window's minimise/restore/close buttons. It is not in the
  match HUD and not in the server window.
- **The QR is the owner's own picture, as given:** `app/assets/launcher/coffee-qr.png`, scaled to
  1000 x 1000 from the 3000 x 3000 attachment on the issue. It is stylised and the owner has
  checked that it scans.

## Change (rom-app, launcher only)

1. **The button.** In the launcher's header, at the top right and always visible on every
   launcher page:
   - **Look:** a yellow (#FFDD00), rounded button with dark text "Buy me a coffee" and a small
     coffee-cup icon in front, after the reference picture on issue #248 (yellow pill, cup,
     dark text).
   - **Font:** use the launcher's existing font. Do not add the cursive font of the picture; its
     licence is not on the project's list.
   - **Icon:** an SVG authored here, in the style of the launcher's other icons
     (`launcher/assets.rs`).
2. **The pop-up.** A click opens a small dialog in the launcher's style, closed by its close
   button, Escape or a click outside. It holds:
   - the QR picture, large enough to scan from a phone (about 280–320 px);
   - the caption "☕ Buy Me a Coffee" (if the launcher's font has no ☕, use the cup icon
     instead of the character);
   - the clickable link `https://buymeacoffee.com/alfu32`, which opens the default browser. Use
     GPUI's own `open_url`; no new dependency.
3. **The Microsoft Store package hides the button.** Microsoft Store policy 10.8.2 asks that
   donations go through its payment request API, or a declared third-party purchase API, and is
   stricter for games. So hide the button when the game runs from its Microsoft Store (MSIX)
   package. Find how the program can tell: Windows package identity (for example
   `GetCurrentPackageFullName`, with `unsafe` allowed in rom-app and a one-line reason), or an
   existing packaging flag or environment the MSIX build sets. Add a test for the decision
   function, and note the behaviour in `packaging/microsoft-store-kit/README.md`. The owner can
   reverse this later.
4. **Docs:** a line in the launcher's documentation (`research/04-hud-and-screens.md` or the
   launcher doc in `app/docs/`, whichever describes the launcher header).

## Scope and checks

- **Files:** rom-app launcher, the asset `app/assets/launcher/coffee-qr.png`, and docs. No
  schema change.
- **Bundling:** assets reach the build as the launcher's other pictures do. Check how
  `hero.jpg` and `backdrop.jpg` are embedded or shipped, and do the same, including in the snap,
  MSIX and other packages, if they copy assets.
- **Screenshots:** of the launcher with the button and of the open pop-up, taken through the
  game's own capture path (`app/assets/launcher/capture.sh` or the launcher's screenshot
  option). Only the game window; no desktop. Save them as `app/docs/img/249-*.png`.
- **Done when:** the release gate passes and the pictures are posted on issue #248 for the
  owner's approval.
