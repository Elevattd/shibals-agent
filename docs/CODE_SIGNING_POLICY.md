# Code signing policy / Política de firma de código

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

## What is signed / Qué se firma

Only the Windows installer of the Shibals agent (`Shibals-Setup-<version>.exe`) and the binaries
it contains: the agent (`shibals-agent.exe`), the NSIS uninstaller and the NSIS plugin DLLs that
the installer extracts while it runs.

Solo el instalador de Windows del agente de Shibals y lo que lleva adentro: el agente, el
desinstalador de NSIS y los plugins de NSIS que el instalador usa mientras corre.

## Where it is built / Desde dónde se compila

- Repository: this repository, branch `main` (protected: no force push), or a `v*` tag on it.
- Build: the GitHub Actions workflow [`.github/workflows/release.yml`](../.github/workflows/release.yml)
  on `windows-latest`. Every signing request is submitted by that workflow with SignPath's GitHub
  integration (origin verification); nothing is signed from a personal computer.
- The NSIS plugin DLLs come from the NSIS distribution that the Tauri CLI downloads (zlib
  license); everything else is built from the source in this repository.

## Roles / Roles

| Role / Rol | Who / Quién |
| --- | --- |
| Committer and reviewer / Commits y revisión | The repository owner / El dueño del repo |
| Approver / Aprueba cada firma | The repository owner / El dueño del repo |

Every signing request is approved manually in SignPath by the approver after checking that it
comes from the expected workflow run. All accounts involved use multi-factor authentication
(GitHub and SignPath).

Cada pedido de firma lo aprueba a mano el dueño del repo en SignPath, después de comprobar que
viene de la corrida esperada del workflow. Las cuentas tienen doble factor (GitHub y SignPath).

## Privacy / Privacidad

The agent only talks to the League of Legends client on the same PC (`127.0.0.1`) and to the
Shibals Lobby server it was built for. It does not send telemetry anywhere else. See the
[README](../README.md) for what it does and does not do.

El agente solo habla con el cliente de League of Legends de la misma PC y con el server de
Shibals Lobby para el que se compiló. No manda telemetría a ningún otro lado. Qué hace y qué no:
en el [README](../README.md).
