# Changelog

## 0.1.0

- First release: `canvas`, `text`, `pixfont`, `theme`, `x` and `shell` from
  the copies in NIRUSETTINGS, NIRUSTORE and NIRUSYS (the newest of each),
  plus `app` for what used to be hard-coded per app (trace and timing
  switches, request property, font cache folder).
- Golden-image harness (`tools/golden.sh`, `tools/golden-compare.py`) and a
  downstream check that builds and compares every app that uses NIRUKIT.
