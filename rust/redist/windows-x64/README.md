# Windows redistributables: DirectX Shader Compiler (DXC)

`dxcompiler.dll` and `dxil.dll` ship beside `ringer-game.exe` in the Windows build
(`scripts/build-windows.sh` copies them, with `THIRD-PARTY-NOTICES-DXC.txt`). With them DX12
compiles shaders with DXC and the first field is ready in seconds; without them wgpu falls back
to FXC and the first field takes about two minutes. `wgpu_settings` (`crates/ringer-game/src/lib.rs`)
picks up `dxcompiler.dll` from the exe folder whatever the working directory is, and prints
`ringer: dx12 shader compiler: DXC <path>` when it does. Vulkan, Linux and the web build do not
use them.

## Source

Both are the Windows SDK 10.0.22621.3233 files for `Windows Kits\10\Redist\D3D\x64\`, unchanged
and Microsoft-signed (signatures valid, not re-signed). DXC release 1.6.2112:

| File | File version | SHA256 |
| --- | --- | --- |
| `dxcompiler.dll` | 1.6.2112.16 | `09f3eca6f019db8789317212631b1762377e27be4e31b26f308c61470fb50f85` |
| `dxil.dll` | 101.6.2112.13 | `055b1cdf0de504cd0c8aa828208c0394252c9ca84744819b1410a065b187bf1d` |

`SHA256SUMS` holds the same hashes; the build script refuses to stage DLLs that do not match.

Where they came from on the build PC: `dxil.dll` is the installed
`C:\Program Files (x86)\Windows Kits\10\Redist\D3D\x64\dxil.dll`. The installed
`Redist\D3D\x64\dxcompiler.dll` there is an older 10.0.19041.685 left by the 19041 SDK (the 22621
installer did not replace it because its version number looks higher); with wgpu 30 it fails
(`DxcCreateInstance failed: No such interface supported`) and DX12 panics at start-up. So
`dxcompiler.dll` was taken from the 22621 SDK's own payload for that same folder: an
administrative extract (`msiexec /a`, nothing installed) of the cached
`C:\ProgramData\Package Cache\{35552522-5930-E1A1-B1E9-FF78918E1543}v10.1.22621.3233\Installers\Windows SDK for Windows Store Apps Tools-x86_en-us.msi`,
file `Windows Kits\10\Redist\D3D\x64\dxcompiler.dll`. (`bin\10.0.22621.0\x64\dxcompiler.dll` is
the same version with a different signature block, but is not on the redistribution list.)

wgpu asks for DXC with shader model 6.8 (DXC 1.8); 1.6 reports 6.6 and wgpu caps what it asks
for accordingly. Checked 2026-12-18 with the DX12 tour of the staged depot on the RTX 3090:
first table ready 3.1 s after the field build, 3.7 s after start, no errors, 22 screenshots.

## Licence basis

- The Windows SDK licence (`Licenses\10.0.22621.0\sdk_license.rtf`, section 2.a "Distributable
  Code") allows distributing the object code of files on the REDIST.TXT list
  (<https://go.microsoft.com/fwlink/?LinkId=524842>, now
  <https://learn.microsoft.com/en-us/legal/windows-sdk/redist>). That list (updated 2024-10-21,
  read 2026-12-18) names `Program Files\Windows Kits\10\Redist\D3D\x64\dxcompiler.dll` and
  `...\D3D\x64\dxil.dll`, "only with your Classic Windows applications" (a desktop exe such as
  this game, not a UWP/Store app).
- Conditions the release has to meet (SDK licence 2.a.ii/iii): ship the files unmodified, add
  significant primary functionality (the game), run them only on Windows, keep Microsoft's
  copyright notices, do not use Microsoft's trademarks to suggest endorsement, show the game's own
  copyright notice, have end users agree to terms at least as protective (the Steam subscriber
  agreement and the game's EULA), and indemnify Microsoft for claims from distributing the game.
- DXC incorporates LLVM/Clang (University of Illinois/NCSA licence), the LLVM System Interface
  Library (Illinois licence, eXtensible Systems copyright) and OpenBSD regex (Henry Spencer and
  BSD licences). Their notices must accompany binary distribution: `THIRD-PARTY-NOTICES-DXC.txt`
  is that section copied unchanged from the SDK's `sdk_third_party_notices.rtf`, and the depot
  carries it beside the DLLs.
