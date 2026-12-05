# License audit and release checks

Checked: 2026-12-05. This is a technical provenance review, not legal advice.

## Bundled UI fonts: resolved

The previous Hack Nerd Font Mono binaries were patched with additional glyph
sets. The upstream [Nerd Fonts audit](https://github.com/ryanoasis/nerd-fonts/blob/master/license-audit.md)
lists mixed licenses and identifies Font Logos as **Unlicensed**. The local
notice covered the Hack base, not all patched glyph sources. This is insufficient
evidence to approve redistribution of those specific patched binaries.

Resolution: remove the patched binaries and embed **unmodified Hack 3.003**
Regular/Bold from [Source Foundry](https://github.com/source-foundry/Hack/tree/v3.003/build/ttf).
The application uses text labels and does not require Nerd Fonts private-use icons.
Font family/style metadata was verified as Hack Regular and Hack Bold.

| File | SHA-256 |
| --- | --- |
| Hack-Regular.ttf | `15f55cc0c85a2988d2b4b3a8cdb5d77fdfbaf319e1bb5309d725db9818fb7125` |
| Hack-Bold.ttf | `5bbf531eff7f8a0c2559c9a0656718e2828a012a9b1f60b5f54006d59a4de8d4` |

[Official license](https://github.com/source-foundry/Hack/blob/v3.003/LICENSE.md):
Hack contributions are MIT; DejaVu contributions are public domain; Bitstream
Vera contributions retain their license and reserved-name conditions.
The font is unmodified and is not named Bitstream/Vera. Keep the complete
[Hack notice](../RustComputharp/computharp-gui-iced/assets/fonts/Hack-LICENSE.md)
with every distributed package. The Linux/Windows release workflow now copies it
to `licenses/Hack-LICENSE.md`.

## Application and references

- The root application license is AGPL v3.
- The inspected NITHlibrary, NITHdmis and nested original Computharp notices
  are GPL v3. Their original projects remain independently licensed and are
  not changed by excluding their gitlinks from this repository.
- Excluding reference repositories does **not** remove attribution/license
  obligations for code or assets adapted from them.
- The existing logo/light-wood asset provenance still needs a release-level
  attribution check. Do not treat a source-directory location as proof of a
  separate permissive asset license.

## Dependency metadata review

`cargo metadata --locked --offline --filter-platform x86_64-unknown-linux-gnu`
enumerated 320 external packages with declared licenses; none lacked a license
field. The inventory includes alternative MIT/Apache choices, BSD, ISC, Zlib,
CC0 and Unicode terms. An Apache/GPL dual-licensed package has a permissive
alternative. Metadata includes more than just code linked into the final binary.

This is **not** a completed third-party notice bundle or a Windows audit.
Before publication, inspect the applicable license files/copyright notices,
include required dependency notices and inspect the Windows-target dependency set.
SPDX metadata alone does not prove full compliance.

The multitouch geometry uses iced's Canvas feature, adding `lyon`,
`lyon_algorithms`, `lyon_geom`, `lyon_path` and `lyon_tessellation`
(MIT OR Apache-2.0), plus `float_next_after` (MIT). Their declared licenses
were checked; they must also be included in the release-level notice review.

## Remaining release gates

- Application source tracking is normalized: `RustComputharp/computharp` is a
  normal directory containing the tracked Rust source, required assets and
  original asset license. Verify release builds from a clean checkout.
- Complete asset attribution and dependency notices for both targets.
- Publish corresponding source under the applicable copyleft requirements.
- Rebuild packages from the reviewed sources. Previously generated archives
  are not retroactively audited or replaced by changing the source font files.
- Hardware/musical validation is owned by the user.
