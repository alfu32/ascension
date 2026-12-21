# Task 250: Tips through Microsoft Store add-ons in the Store package

Owner, chat 2026-12-19: "seeing that this is a game then i will need to setup payment through ms
store ... maybe as addons ... can we link the payment for these addons the same way we setup buy
me a coffee". Then: "yes write task 250, i'll send the store ids later". Issue #249.

Background:
- Task 249 adds the "Buy me a coffee" button to the launcher and hides it in the Microsoft Store
  (MSIX) package.
- The reason: Microsoft Store policy 10.8.2 lets games take payments only through Microsoft's
  commerce, and the Store's third-party payment option is for non-game products.
- This task gives the Store package the same button, paid through Store add-ons.
- The tips unlock nothing (owner, editions decision of 2026-11-30: every gameplay feature is
  free).

## Change (rom-app launcher, Windows only)

1. **Tip add-ons as data.** The add-ons are listed in one small data file, e.g.
   `app/assets/launcher/store-tips.json`: per tip, its Store ID (`9N…`, from Partner Center), its
   label ("Coffee", "Lunch", "Dinner" or as the owner names them) and an icon. The owner sends the
   IDs later. While the list is empty, the button stays hidden in the Store package, as in task 249.
   - Decide with the owner whether the price shown comes from the Store or is not shown; the
     purchase dialog always shows it. Prefer asking the Store for each add-on's formatted price
     (`StoreContext.GetStoreProductsAsync`) over writing prices in the file.
2. **In the Store package,** the yellow button opens a pop-up with one button per tip. A click
   calls `Windows.Services.Store.StoreContext.RequestPurchaseAsync(storeId)`, so Microsoft's own
   purchase dialog opens.
   - The game is a desktop program, so the `StoreContext` must be given the launcher window's
     handle (`IInitializeWithWindow` on the context, with the HWND from GPUI's raw window handle).
   - After a purchase the pop-up says thank you. A cancelled, failed or network-less purchase
     shows a short, plain message, never an error code.
   - The tips are consumable. If the Store marks them Store-managed, report the fulfilment as the
     API asks, so they can be bought again.
3. **Every other build** (snap, Windows zip, Linux, macOS) is unchanged: the QR, the caption and
   the buymeacoffee.com link of task 249.
4. **Dependency:** the `windows` crate (MIT or Apache-2.0), with only the features needed
   (`Services_Store`, `Foundation`, `Win32_UI_Shell` for `IInitializeWithWindow`,
   `Win32_Foundation`), behind `cfg(windows)`.
   - Use the version already in the lock file if there is one.
   - Run `python3 -I scripts/release/third_party_notices.py` after adding it.
   - `unsafe` only where the API needs it, each with a one-line reason.
5. **Docs:**
   - `packaging/microsoft-store-kit/README.md` and `documentation/SUBMISSION.md`: how to create
     the add-ons in Partner Center (consumable, "unlocks nothing" description, price tiers), where
     their IDs go, and that no third-party payment checkbox is needed, because the payment is
     Microsoft's own.
   - The launcher doc line from task 249.

## Testing

- **Unit tests** for:
  - reading `store-tips.json`;
  - the show or hide decision: Store package and IDs → add-on pop-up; Store package without IDs
    → hidden; not the Store package → Buy Me a Coffee.
- **The purchase itself** can only be tried from a Store-installed package (the Store's sandbox
  or a flight ring, owner's account). Build and clippy on Windows run in the Release workflow's
  Windows jobs. Locally, make sure `cargo check --target x86_64-pc-windows-msvc` passes if that
  target is installed, or that the `cfg(windows)` code is reached by CI. Say plainly what could
  not be run.

## Windows compile check in CI (added 2026-12-21)

CI (`.github/workflows/ci.yml`) builds only on Linux, so `cfg(windows)` code is compiled only by
the Release workflow. Add a CI job on `windows-latest` that runs
`cargo check -p rom-app --locked` (and `cargo clippy -p rom-app --locked -- -D warnings` if it
fits in time), so the Store code is compiled on every push. Reuse the toolchain and cache setup
of the Release workflow's `desktop` job.

## Order

Task 249 is merged (0.211.0). The owner created the three add-ons on 2026-12-21 (coffee, lunch,
dinner; icons and descriptions in `packaging/microsoft-store-kit/artwork/addons/`). The code can land before the
IDs arrive; the button turns on in the Store package once the owner's IDs are in the file.
