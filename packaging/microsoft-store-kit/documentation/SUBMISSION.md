# Submitting Ascension to the Microsoft Store

Store ID `9NMRFVFPS745`, package identity `K3D0.Ascension-CE`, publisher
`CN=7F0CBC95-8035-4AF2-9B17-C38D58351CE5` (`packaging/msstore-identity.txt`).

1. **Packages.** The Release workflow can submit them (see "Release to the Microsoft Store" in the kit's `README.md`); by hand: download `ascension-X.Y.Z-windows-x64.msix` and
   `ascension-X.Y.Z-windows-arm64.msix` from the GitHub release and upload both in the
   submission's Packages section. The Store re-signs them. The package version is the app
   version with 1 added to the major number (app 0.0.113 is package 1.0.113.0; app 0.149.0 is package 1.149.0.0).
2. **Store listings.** In Store listings choose *Import listings* and select the folder
   `packaging/microsoft-store/` (one CSV, ten screenshots, four logos). Before the first
   import, export the listing once from Partner Center and compare its field rows and
   language columns with `source/listingData-9NMRFVFPS745-template.csv`; if they differ,
   replace the template's rows with the export's and run `build_submission.py` again.
   The import fills every language: description, features, search terms, release notes and
   the ten screenshot captions. Microsoft asks for *What's new in this version* (the
   `ReleaseNotes` row) to be left blank on an app's first submission: if Ascension has not
   been published in the Store yet, clear that field in Partner Center after the import. The 36 languages other than English are drafts; have them
   read by native speakers when possible (`documentation/LANGUAGES.md`).
   The CSV references the four logos only. `artwork/` also holds the two Windows 10 tile
   overrides (150 x 150 and 71 x 71); upload them by hand only if the package's own tiles
   should be replaced, and leave *Override logos for Windows 10* off otherwise.
3. **Privacy policy.** Enter `https://ascension-euw-1.duckdns.org/privacy`: the game's site
   (`site/`) publishes `PRIVACY.md` there. `documentation/privacy.html` is the same text as a
   single file, for any other host.
4. **Age rating.** Fill in the questionnaire: historical and futuristic combat between small
   figures, no blood; unrestricted text chat with other players only in optional network
   games that players set up themselves.
5. **Notes for certification**: paste `CERTIFICATION.md`.
6. **Product name.** The listing title and the package display name are `Ascension-CE`
   (`packaging/windows/store-identity.json`, `displayName`), a name reserved for this
   product in Partner Center. The builder refuses a listing whose title differs. Do not
   change it without reserving the new name first.
7. **Tip add-ons** (task 250). Three consumable add-ons, "Buy me a coffee", "Buy me lunch" and
   "Buy me dinner": developer-managed, a price tier each, all markets, the description that
   says the tip unlocks nothing and the 300 x 300 icon from `artwork/addons/` (its
   `README.md`). Their Store IDs go in `app/assets/launcher/store-tips.json` (`storeId`; an
   empty ID hides that tip). The payment is Microsoft's own purchase dialog, so no third-party
   payment option is checked. Steps and testing: the kit's `README.md`, "Tips through Store
   add-ons".

Nothing in this kit talks to Partner Center; import and submission are done by hand.
