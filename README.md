# shibals-agent

Agente de PC de **Shibals Lobby**: una app de bandeja para Windows en **Rust + Tauri 2** que
deja manejar la partida encontrada y la selección de campeones de League of Legends **desde el
celular**. Habla con el cliente de LoL por la LCU API (local, `127.0.0.1`) y con
`shibals-server` por un WebSocket **saliente** (nadie abre puertos en su casa). Durante la
partida **duerme**: solo escucha el fin de la partida.

Licencia [MIT](LICENSE). Este repo es solo el agente que se instala en la PC; el server y la web
de Shibals Lobby no son públicos.

## Qué hace

Solo ejecuta una **lista blanca** de comandos tipados (`AgentCommand` en
`crates/shibals-domain`) que llegan del celular del dueño de la PC, vinculada a su cuenta:

- Aceptar o rechazar la partida encontrada, y aceptarla sola si se activa auto-aceptar.
- En la selección de campeones: marcar y confirmar bans y picks, hechizos, una página de runas
  propia llamada "Shibals", skins y chromas desbloqueados y las runas recomendadas del cliente.
- Armar la partida: crear el lobby de una cola que ofrece el cliente o una personalizada de cuatro
  plantillas fijas, elegir las dos líneas, invitar amigos conectados y buscar o cancelar.
- Contarle al celular el estado: si el cliente está abierto, la fase, el lobby y la selección de
  campeones.

## Qué **no** hace

- **Nada dentro de la partida.** No lee ni toca el juego, no hay overlay ni nada en la memoria
  del juego: mientras se juega, el agente duerme.
- **No es un proxy del LCU.** Nunca reenvía un método o una ruta del cliente que llegue por la
  red: cada comando es un tipo cerrado con su ruta fija. No toca tienda, RP/BE, chat ni la
  cuenta. De los amigos solo lee la lista (cuando el dueño la pide) e invita al lobby a los que
  elige; una cola o un amigo que no leyó él mismo nunca llega al cliente.
- No manda fuera de la PC la clave del LCU ni ids de la cuenta de Riot (`puuid`, `summonerId`):
  solo el nombre de la PC (al vincularla), los ids que necesita el celular (campeones,
  posiciones, runas, hechizos, skins, colas) y los Riot ID de los miembros del lobby y de los
  amigos conectados, estos últimos solo cuando el dueño los pide para invitar (cada amigo va con
  un id opaco al azar).
- No manda telemetría: solo habla con el cliente de LoL y con el server para el que se compiló.

## Firma de código

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/). Los instaladores publicados se compilan en GitHub
Actions desde este repo y los firma SignPath (editor: **SignPath Foundation**); ver
[`docs/CODE_SIGNING_POLICY.md`](docs/CODE_SIGNING_POLICY.md).

## Requisitos

- Windows 10/11 x64 con WebView2 (viene con Windows 11).
- **Visual Studio Build Tools** con "Desarrollo para el escritorio con C++":
  `winget install --id Microsoft.VisualStudio.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`.
- **Rust** con `rustup` (`winget install --id Rustlang.Rustup`); la versión la fija
  `rust-toolchain.toml` y se baja sola. `cargo install cargo-deny --locked` para el verify.
- Node 24 y npm (para la `ui/` y la CLI de Tauri).
- **Smart App Control apagado** para compilar (Seguridad de Windows → Control de aplicaciones y
  navegador): si está activado, bloquea los `.exe` sin firmar que compila cargo (`os error 4551`).

## Compilar

```powershell
npm install                  # CLI de Tauri
npm --prefix ui install      # las ventanitas (React + Vite)
npm run dev                  # agente en modo desarrollo, con la ui en http://localhost:5191
npm run build                # .exe de release en target\release\shibals-agent.exe
npm run verify               # formato, clippy, tests, cargo deny, scripts y ui (desde C:\)
```

El agente arranca sin ventana: aparece un círculo en la bandeja (gris sin cliente, verde
conectado, verde oscuro en partida). Clic → **Vinculación** muestra el código para vincular la PC;
**Diagnóstico** muestra el modo y la fase en vivo; **Arrancar con Windows** lo prende o lo apaga;
**Salir** lo cierra.

Contra un server local: server en `http://localhost:8100` (el valor por defecto) y `npm run dev`
con el cliente de LoL abierto. Los tests de integración contra el cliente real corren con
`LCU_TEST=1`.

## Cómo funciona

**Liviano.** Corre en la PC mientras se juega: un solo hilo de `tokio` (`current_thread`), sin
polling del cliente (lee la carpeta de Riot y vigila el `lockfile`), colas acotadas, modo
eficiencia de Windows y prioridad baja. En partida suelta todo salvo la fase y recorta su memoria.

**Vincular la PC.** La primera vez (o si se desvincula desde la web) pide un código al server,
abre el navegador en `/vincular?code=…` y lo muestra en una ventana, como un Smart TV (RFC 8628).
Al confirmarlo en la web, el token de la PC queda cifrado con DPAPI en
`%LOCALAPPDATA%\Shibals\device.bin` (ligado al usuario de Windows); el server solo guarda su hash.

**Partida encontrada.** `accept-ready-check` y `decline-ready-check`. Con auto-aceptar activo en
la cuenta, la PC acepta sola a los 2 s si nadie respondió, aunque el celular esté apagado.

**Selección de campeones.** `hover-champion` y `lock-champion` (el agente busca él mismo la
acción del jugador y valida contra la lista de permitidos del LCU), `set-summoner-spells`,
`set-rune-page` (siempre en la página "Shibals": la edita o la crea, y **nunca borra una página
del jugador**; sin lugar contesta `rune-pages-full`), `select-skin` (solo ids desbloqueados) y
`apply-recommended-runes` (una de las recomendadas que el agente ya leyó del cliente).

**Instalador.** `Shibals-Setup-<versión>.exe` (NSIS, < 10 MB), en castellano y **por usuario**
(`%LOCALAPPDATA%\Shibals`, sin administrador). Queda arrancando con Windows (valor `Shibals` de
`HKCU\…\Run`, con la ruta entre comillas). Si falta WebView2, baja su instalador chico de
Microsoft. Desinstalar borra `%LOCALAPPDATA%\Shibals` (token y logs).

**Actualizaciones firmadas.** Con la PC vinculada y conectada, pregunta al server al arrancar y
cada 6 h, **nunca en partida**. Baja la versión nueva recién cuando se puede instalar (cliente
cerrado, sin lobby o en el lobby), **verifica la firma** con la clave pública de
`app/tauri.conf.json` (atada a la versión) y la instala en modo pasivo. Una versión sin firma
válida, firmada para otra versión o que manda a bajar el instalador de otro host se rechaza y
queda en el log: aunque alguien tomara el server, no podría mandar un `.exe` trucho.

## Publicar una versión

Hay **dos firmas**: la de **Windows** (Authenticode, la hace SignPath en GitHub Actions) y la del
**updater** (una clave Ed25519 propia que vive solo en la PC de quien publica). Van en ese orden:
Authenticode cambia los bytes, así que la del updater se hace sobre el instalador ya firmado. La
clave del updater **nunca** va a GitHub.

1. Subí `version` en `package.json` y en `Cargo.toml` (`[workspace.package]`, tienen que
   coincidir) y anotá los cambios en el changelog (las notas salen de esa sección o de
   `[Sin publicar]`). Commit, push y un tag `v<versión>` (o "Run workflow" a mano).
2. El workflow **release** compila en `windows-latest` y pide tres firmas a SignPath (el agente y
   los plugins de NSIS; el desinstalador; el instalador), cada una con aprobación manual. Al final
   verifica que todo esté firmado por SignPath Foundation y deja el artifact
   `Shibals-Setup-<versión>`.
3. Bajá el artifact y, en una terminal (las variables viven solo en esa sesión):

```powershell
$env:SHIBALS_SERVER_URL = 'https://<host del server>'   # la misma de la variable del repo
$env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\shibals.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [Net.NetworkCredential]::new('', (Read-Host 'Contraseña de la clave' -AsSecureString)).Password
npm run release:from-ci -- "$env:USERPROFILE\Downloads\Shibals-Setup-<versión>.exe"
$env:DOWNLOADS_DIR = 'C:\ruta\a\downloads' ; npm run release:upload
```

`release:from-ci` corta si el instalador no tiene firma de Windows `Valid` de **SignPath
Foundation**, si su versión no es la de `package.json`, si pesa 10 MB o más, o si falta la clave
del updater. Si está todo bien, lo firma para el updater (`--app-version`) y arma
`release\<versión>\` con el `.exe`, el `.sig` y el `latest.json`. `release:upload` los copia a
`DOWNLOADS_DIR` (la carpeta que sirve el server), con el `latest.json` al final.

**Para pruebas**, `npm run release` (mismas variables) compila y firma todo en la PC, **sin**
firma de Windows: Smart App Control lo bloquea y SmartScreen avisa.

**SmartScreen** puede seguir avisando con el instalador firmado los primeros días, hasta que
junte reputación.

### Clave del updater (una sola vez)

```powershell
npm run tauri signer generate -- -w "$env:USERPROFILE\.tauri\shibals.key"
```

Pide una contraseña y crea `shibals.key` (privada) y `shibals.key.pub` (pública). La pública va
en `app/tauri.conf.json` (`plugins.updater.pubkey`). **La privada nunca va al repo ni a otra
PC**: respaldo de la clave y la contraseña fuera de la PC. Si se pierden, las PCs no aceptan más
actualizaciones y hay que reinstalar a mano con una clave nueva.

### GitHub y SignPath (una sola vez)

En el repo, Settings → Secrets and variables → Actions:

- **Secret** `SIGNPATH_API_TOKEN`.
- **Variables** `SHIBALS_SERVER_URL` (queda dentro del binario, no es secreta),
  `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG` y
  `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`.

En SignPath, la configuración de artifact es
[`docs/signpath-artifact-configuration.xml`](docs/signpath-artifact-configuration.xml) y el
proyecto se vincula al repo con el *trusted build system* de GitHub.

## Comandos

| Comando | Qué hace |
| --- | --- |
| `npm run dev` | `tauri dev`: agente + `ui/` con recarga |
| `npm run build` | Compila la `ui/` y el `.exe` de release, sin instalador |
| `npm run verify` | `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo deny`, los tests de `scripts/` y el verify de la `ui/` (también en GitHub, `verify.yml`) |
| `npm run release:from-ci -- <instalador>` | Valida el instalador firmado en CI, lo firma para el updater y arma `release\<versión>\` |
| `npm run release` | Para pruebas: instalador sin firma de Windows, `.sig` y `latest.json` |
| `npm run release:upload` | Copia esa versión a `DOWNLOADS_DIR` |
| `npm run tauri signer generate -- -w <archivo>` | Genera la clave del updater |
| `node scripts/generate-icon.mjs` | Vuelve a dibujar `app/icons/icon.ico` |
| `node scripts/generate-installer-images.mjs` | Vuelve a dibujar `app/nsis/header.bmp` (150×57) y `sidebar.bmp` (164×314), reemplazables por BMP de 24 bits del mismo tamaño |

## Variables de entorno

| Variable | Para qué |
| --- | --- |
| `SHIBALS_LOG` | `debug` para logs detallados (incluye cuánto tarda cada evento). Por defecto `info` |
| `LCU_TEST` | `1` para correr los tests de integración contra el cliente de LoL abierto |
| `SHIBALS_SERVER_URL` | Dirección del server (`https://host`). Por defecto, `http://localhost:8100` (o la fijada al compilar con la misma variable). `http://` solo se acepta para esta misma PC |
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Solo para `npm run release` y `release:from-ci`, en la terminal. Nunca en un archivo del repo |
| `DOWNLOADS_DIR` | Solo para `npm run release:upload`: adónde copiar la versión |

Logs: `%LOCALAPPDATA%\Shibals\logs` (rotación diaria, 3 archivos, 1 MB por día como mucho).
Nunca incluyen la clave del LCU ni el token de la PC.

## Estructura

| Carpeta | Qué tiene |
| --- | --- |
| `crates/shibals-domain` | Fases, modos, credenciales del LCU, lista blanca, mensajes del canal (puro, sin E/S) |
| `crates/shibals-core` | Casos de uso (`watch_client`, `link_supervisor`, `pair_device`…) y puertos como traits |
| `crates/shibals-lcu` | Lockfile, TLS de Riot, HTTPS y WebSocket WAMP: los endpoints del LCU viven solo acá |
| `crates/shibals-link` | Canal con el server: vinculación por HTTP y WebSocket con TLS |
| `crates/shibals-win` | Modo eficiencia, memoria, procesos, DPAPI, abrir el navegador y arrancar con Windows (único crate con `unsafe`) |
| `app/` | Tauri: bandeja, ventanas, updater, logs y composición. `app/nsis/`: imágenes y pasos propios del instalador |
| `ui/` | Las ventanitas (React + TS) |
| `scripts/` | Publicar versiones (`release*.mjs`), el `signCommand` de CI y la verificación de firmas (`*.ps1`) |
| `.github/` | Workflows `verify` (cada push y PR) y `release` (compilar y firmar con SignPath) |
