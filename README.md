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

Política de privacidad: [`docs/PRIVACY.md`](docs/PRIVACY.md).

## Cómo se instala

Desde la **Microsoft Store**: el paquete MSIX lo firma Microsoft al publicarlo, así que Windows
no avisa (SmartScreen) ni lo bloquea (Smart App Control), y la Store lo mantiene actualizado.
También hay un instalador NSIS sin firma de Windows, para instalarlo a mano (ver "Instalador").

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

**Microsoft Store (MSIX).** `npm run msix` compila el agente y arma
`target\msix\Shibals_<versión>.0_x64.msix` con el manifiesto de `app/msix/AppxManifest.xml` y
los logos de `app/msix/Assets/` (los dibuja `scripts/generate-icon.mjs`). El paquete es una app de
escritorio común (`runFullTrust`) y arranca con Windows por la tarea de inicio `ShibalsStartup`
del manifiesto (activada por defecto; la bandeja la prende y la apaga, y Windows la muestra en el
Administrador de tareas → Aplicaciones de inicio). Instalado así, el agente **no usa su updater**:
lo actualiza la Store. Lo que escribe en `%LOCALAPPDATA%` queda en la carpeta privada del paquete,
y desinstalarlo lo borra.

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

### En la Microsoft Store

1. Subí `version` en `package.json` y en `Cargo.toml` (`[workspace.package]`, tienen que
   coincidir; la Store pide x.y.z sin sufijos y siempre más alta que la anterior) y anotá los
   cambios en el changelog. Commit, push y un tag `v<versión>` (o "Run workflow" a mano).
2. El workflow **release** compila en `windows-latest` y deja el artifact
   `Shibals_<versión>.0_x64` con el `.msix`. Necesita las variables del repo
   `SHIBALS_SERVER_URL` y `SHIBALS_MSIX_IDENTITY_NAME`, `SHIBALS_MSIX_PUBLISHER` y
   `SHIBALS_MSIX_PUBLISHER_DISPLAY_NAME` (Partner Center → la app → Identidad del producto).
3. En Partner Center: la app → nuevo envío → **Paquetes** → subí el `.msix` → enviar a
   certificación. La Store lo firma y, cuando lo aprueba, lo actualiza sola en cada PC.

Lo mismo en la PC: `npm run msix` con esas cuatro variables en la terminal. **Para probarlo antes
de subirlo**, sin las variables `SHIBALS_MSIX_*` arma un paquete de prueba
(`…_x64-dev.msix`, identidad `Shibals.Dev`) que se instala con el **Modo de desarrollador** de
Windows activado: `Add-AppxPackage -Register target\msix\layout\AppxManifest.xml`.

### Instalador para instalar a mano

Firmado solo para el **updater** (una clave Ed25519 propia que vive solo en la PC de quien
publica; **nunca** va a GitHub), sin firma de Windows: Smart App Control lo bloquea y SmartScreen
avisa.

```powershell
$env:SHIBALS_SERVER_URL = 'https://<host del server>'
$env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\shibals.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [Net.NetworkCredential]::new('', (Read-Host 'Contraseña de la clave' -AsSecureString)).Password
npm run release
$env:DOWNLOADS_DIR = 'C:
uta\downloads' ; npm run release:upload
```

`release` corta si la versión de `package.json` y `Cargo.toml` no coinciden, si el instalador
pesa 10 MB o más, o si falta la clave del updater, y arma `release\<versión>\` con el `.exe`, el
`.sig` y el `latest.json`. `release:upload` los copia a `DOWNLOADS_DIR` (la carpeta que sirve el
server), con el `latest.json` al final.

### Clave del updater (una sola vez)

```powershell
npm run tauri signer generate -- -w "$env:USERPROFILE\.tauri\shibals.key"
```

Pide una contraseña y crea `shibals.key` (privada) y `shibals.key.pub` (pública). La pública va
en `app/tauri.conf.json` (`plugins.updater.pubkey`). **La privada nunca va al repo ni a otra
PC**: respaldo de la clave y la contraseña fuera de la PC. Si se pierden, las PCs no aceptan más
actualizaciones y hay que reinstalar a mano con una clave nueva.

### GitHub (una sola vez)

En el repo, Settings → Secrets and variables → Actions → **Variables** (ninguna es secreta):
`SHIBALS_SERVER_URL` (queda dentro del binario) y las tres de la identidad de la Store
(`SHIBALS_MSIX_IDENTITY_NAME`, `SHIBALS_MSIX_PUBLISHER` y `SHIBALS_MSIX_PUBLISHER_DISPLAY_NAME`).

## Comandos

| Comando | Qué hace |
| --- | --- |
| `npm run dev` | `tauri dev`: agente + `ui/` con recarga |
| `npm run build` | Compila la `ui/` y el `.exe` de release, sin instalador |
| `npm run verify` | `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo deny`, los tests de `scripts/` y el verify de la `ui/` (también en GitHub, `verify.yml`) |
| `npm run msix` | Paquete MSIX de la Store en `target\msix\` (sin las variables `SHIBALS_MSIX_*`, uno de prueba local) |
| `npm run release` | Instalador sin firma de Windows, `.sig` y `latest.json`, para instalar a mano |
| `npm run release:upload` | Copia esa versión a `DOWNLOADS_DIR` |
| `npm run tauri signer generate -- -w <archivo>` | Genera la clave del updater |
| `node scripts/generate-icon.mjs` | Vuelve a dibujar `app/icons/icon.ico` y los logos de `app/msix/Assets/` |
| `node scripts/generate-installer-images.mjs` | Vuelve a dibujar `app/nsis/header.bmp` (150×57) y `sidebar.bmp` (164×314), reemplazables por BMP de 24 bits del mismo tamaño |

## Variables de entorno

| Variable | Para qué |
| --- | --- |
| `SHIBALS_LOG` | `debug` para logs detallados (incluye cuánto tarda cada evento). Por defecto `info` |
| `LCU_TEST` | `1` para correr los tests de integración contra el cliente de LoL abierto |
| `SHIBALS_SERVER_URL` | Dirección del server (`https://host`). Por defecto, `http://localhost:8100` (o la fijada al compilar con la misma variable). `http://` solo se acepta para esta misma PC |
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Solo para `npm run release`, en la terminal. Nunca en un archivo del repo |
| `SHIBALS_MSIX_IDENTITY_NAME`, `SHIBALS_MSIX_PUBLISHER`, `SHIBALS_MSIX_PUBLISHER_DISPLAY_NAME` | Solo para `npm run msix`: la identidad del paquete que da Partner Center |
| `DOWNLOADS_DIR` | Solo para `npm run release:upload`: adónde copiar la versión |

Logs: `%LOCALAPPDATA%\Shibals\logs` (instalado desde la Store, dentro de la carpeta privada del
paquete: `%LOCALAPPDATA%\Packages\<paquete>\LocalCache\Local\Shibals\logs`; rotación diaria, 3 archivos, 1 MB por día como mucho).
Nunca incluyen la clave del LCU ni el token de la PC.

## Estructura

| Carpeta | Qué tiene |
| --- | --- |
| `crates/shibals-domain` | Fases, modos, credenciales del LCU, lista blanca, mensajes del canal (puro, sin E/S) |
| `crates/shibals-core` | Casos de uso (`watch_client`, `link_supervisor`, `pair_device`…) y puertos como traits |
| `crates/shibals-lcu` | Lockfile, TLS de Riot, HTTPS y WebSocket WAMP: los endpoints del LCU viven solo acá |
| `crates/shibals-link` | Canal con el server: vinculación por HTTP y WebSocket con TLS |
| `crates/shibals-win` | Modo eficiencia, memoria, procesos, DPAPI, abrir el navegador, arrancar con Windows y si vino de la Store (único crate con `unsafe`) |
| `app/` | Tauri: bandeja, ventanas, updater, logs y composición. `app/msix/`: manifiesto y logos del paquete de la Store; `app/nsis/`: imágenes y pasos propios del instalador |
| `ui/` | Las ventanitas (React + TS) |
| `scripts/` | Publicar versiones (`msix*.mjs` para la Store, `release*.mjs` para el instalador) y dibujar el ícono |
| `.github/` | Workflows `verify` (cada push y PR) y `release` (arma el `.msix` de la Store) |
