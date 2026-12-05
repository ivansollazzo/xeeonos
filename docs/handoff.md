# XeeonOS: come andare avanti da solo

Guida per Ivan (aggiornata al 3 dicembre 2026): lo stato del progetto, il lavoro di ogni
giorno, versioni e canali, cosa resta da fare.

## Dove siamo

- **Sistema base** (fase 1): immagine sigillata (`/usr` erofs + dm-verity),
  aggiornamenti A/B firmati da ghcr (`xctl update`), ritorno automatico alla
  versione precedente, canali (`xctl channel`), installazione dalla ISO,
  Recovery, cifratura LUKS2, snapshot dei dati, firewall. Provato dal vivo
  sul ThinkPad T14 AMD.
- **Secure Boot e TPM** (fase 2): le build pubblicate sono firmate con la tua
  chiave, che si registra da sola al primo avvio dopo l'installazione. Sul
  ThinkPad gira con Secure Boot acceso e sblocco TPM; la chiave di firma
  degli aggiornamenti ha una copia fuori dal PC.
- **Desktop** (fase 3): GNOME su Wayland con GDM, audio PipeWire,
  Bluetooth; modulo `tools` (SSH, server spento, `xctl ssh-server on|off`; FUSE 2 per le AppImage); estensioni di
  sistema (`xctl extensions`: flatpak e printing incluse; quelle opzionali, podman,
  distrobox, docker, rocm, rocm-sdk e touchpad T14, nel repository
  `xeeonos-extensions`).
- **Rilasci**: `testing` e `stable`, con "Update Arch snapshot" e "Create
  new stable". Stable: 26.11.1, 26.11.2, 26.12.1 (3 dicembre 2026, snapshot
  Arch del 2026/12/02).
- **App `.xapp`**: estensione opzionale `xapp` di `xeeonos-extensions`, solo
  su testing. Funziona (formato firmato, sandbox, permessi, wizard `xapp
  create`), ma lo sviluppo è **in pausa** dal 3 dicembre 2026: si corregge
  solo se si rompe. Le ricette stanno in `xeeonos-applications`.

Ogni cosa ha la sua pagina in `docs/` (in inglese): `modules.md` è l'indice
dei moduli, `extensions.md` delle estensioni.

## Il lavoro di ogni giorno

1. Un ramo per ogni modifica, partendo da `testing`.
2. Una pull request verso `testing` (per una correzione già uscita su stable,
   poi un backport verso `stable`). La CI (`.github/workflows/build.yml`)
   costruisce tutto e lancia un test per funzione (`tools/ci/<nome>.sh`), in
   parallelo: circa un'ora e mezza.
3. Se un test fallisce: apri il job, leggi la fine del log (la console della
   macchina virtuale è copiata lì; i log completi sono negli artifact
   `serial-logs-<test>`). Correggi e fai push: la CI riparte.
   - Se hai cambiato solo test o documentazione dopo un run **fallito o
     annullato**, la CI riusa le immagini e rifà solo i test (molto più
     veloce). Un push annulla il run in corso: correggi appena capisci il
     problema, senza aspettare gli altri test.
   - Nelle pull request girano davvero solo i test toccati dalla modifica
     (`tools/ci/affects.txt`); gli altri diventano verdi subito. Dopo il
     merge, sul ramo, girano sempre tutti.
   - Un test che fallisce per caso: "Re-run failed jobs", una volta sola.
4. Tutto verde: "Ready for review" → "Merge pull request" → "Confirm merge" →
   "Delete branch".
5. Dopo il merge, la CI di `testing` pubblica la nuova versione su
   `ghcr.io/ivansollazzo/xeeonos:testing`, firmata.

Un test nuovo: uno script in `tools/ci/`, una riga nella matrice di
`build.yml`, una riga in `tools/ci/README.md`, e dopo il merge il suo nome
("Test <nome>") tra i controlli richiesti della ruleset dei rami `testing` e
`stable` (Settings → Rules → Rulesets).

Per provare a mano un'immagine: scarica l'artifact `disk-image` o
`xeeonos-iso` del run e avviala in una macchina virtuale UEFI.

## Snapshot di Arch

Lo snapshot lo scegli tu, niente lo sposta da solo: Actions → **Update
Arch snapshot** → "Run workflow". Scegli il ramo (`testing`, dove vanno i nuovi
snapshot) e la data (`AAAA/MM/GG`, oppure vuota per
il più recente). Si apre (o si aggiorna) la pull request "Arch snapshot
<data>", con le notizie di Arch e i pacchetti che cambiano. Se è in bozza,
leggi le notizie prima. Se la CI è verde, uniscila; se lo snapshot non ti
convince, non unirla e rilancia con un'altra data.

Serve una volta sola il secret `XEEONOS_BOT_TOKEN`: GitHub → il tuo avatar →
Settings → Developer settings → Fine-grained tokens → Generate new token;
i repository xeeonos e xeeonos-extensions; permessi "Contents" e "Pull
requests" in lettura e scrittura. Poi nel repository: Settings → Secrets and
variables → Actions → New repository secret, nome `XEEONOS_BOT_TOKEN`.
Senza, il workflow dice solo cosa farebbe.

## Versioni e canali

Le versioni seguono il mese (`AA.MM`: 26.11, a gennaio 27.1). Ramo = canale
(dettagli in `docs/updates.md`):

| Ramo | Cosa | Versioni |
|---|---|---|
| `testing` | quello che verrà: novità, nuovi snapshot; ogni merge pubblica | `26.12-testing.7` |
| `stable` | versioni fisse; solo backport da testing | `26.12.1`, `26.12.2` |

`testing` è dove si lavora: le novità e le correzioni vanno lì con una
pull request; se una correzione serve anche su stable, una seconda pull
request verso `stable` (backport).

**Pubblicare una versione stable**: tutto entra in `stable` con una pull
request, e **ogni merge pubblica**. Aggiornamento normale: Actions →
**Update Arch snapshot** su `testing` (merge quando è verde), poi Actions →
**Create new stable** → "Run workflow" su `testing`: apre la pull request
da testing (congelato in un ramo `new-stable-<n>`) verso `stable`. Il
resto (correzioni di xctl, aggiornamenti urgenti di Arch, che spostano
tutto lo snapshot) lo fai con Claude Code, con una pull request apposita
verso `stable`. Le pull request verso stable fanno tutti i test, più
l'aggiornamento dalla stable di oggi e tutte le estensioni opzionali sulle
nuove immagini. Al merge, il workflow **Publish stable** calcola il numero
(`AA.MM.S`: S cresce a ogni pubblicazione del mese, poi riparte: 26.12.1,
26.12.2, 27.1.1), costruisce, rifà tutti i test e, solo se è tutto verde,
pubblica la versione firmata sul canale `stable` e crea la release GitHub
`v26.12.2` con la ISO (segnata "Latest"; crea anche il tag `v26.12.2`).
Ogni merge su `testing` mette la sua ISO in una pre-release
(`v26.12-testing.7`): resta solo l'ultima. Nelle release c'è la ISO **di
rete** (solo il sistema live, circa 750 MB: durante l'installazione scarica
XeeonOS dal canale, serve Internet); la ISO **completa** (2,6 GB, installa
senza rete) supera il limite di 2 GB di GitHub e resta nell'artifact
`xeeonos-iso` della run.
Se qualcosa è rosso non esce niente: "Re-run failed jobs", oppure una
nuova pull request di correzione verso `stable`.

Un sistema cambia canale con `sudo xctl channel set testing` (o `stable`), poi `sudo xctl update`.

Le estensioni sono compatibili esattamente con una versione: ogni versione
pubblicata ha le sue. Le opzionali le costruisce e pubblica il repository
`xeeonos-extensions` (rami `testing` e `stable` come qui), da solo, ogni
volta che XeeonOS pubblica una versione.

## Le chiavi

- Firma degli aggiornamenti: secret `XEEONOS_SIGNING_KEY` + la tua copia.
  Fingerprint `58AE3043…A7ACBBA98DC0A7D8`. Se la perdi, i sistemi installati
  non accettano più aggiornamenti: tienine una copia fuori dal PC.
- Secure Boot: secret `XEEONOS_SECUREBOOT_KEY` + la tua copia (certificato
  fino al 2046).
- Mai metterle nel repository o in un messaggio.

## Cosa resta da fare

In ordine (deciso il 3 dicembre 2026):

1. **Menu di avvio sul ThinkPad**: fatto nella PR #62 (loader.conf di
   XeeonOS, menu visibile 2 secondi, `xctl boot-menu`,
   [boot-menu.md](boot-menu.md)); resta da provare sul PC vero.
2. **App "Aggiornamenti XeeonOS"** ("XeeonOS Updates"): fatta (GTK 4 +
   libadwaita, notifica, barra di avanzamento, Annulla, aggiornamento delle
   sole estensioni di sistema, preferenze canale e intervallo, inglese +
   italiano, password sempre chiesta; [update-app.md](update-app.md)). Più
   avanti: una pagina in Impostazioni di GNOME.
3. **Aggiornamenti delta**: fatti. `xctl update` scarica solo i pezzi di
   `/usr` che mancano (circa 130-270 MB invece di 1,7 GB con lo stesso
   snapshot, circa 550 MB con uno snapshot nuovo) e, se qualcosa non va,
   scarica l'immagine intera come prima ([updates.md](updates.md#delta-updates)).
   Le build precedenti continuano a scaricare l'immagine intera.
4. **Controllo sicurezza**: ogni notte, contro security.archlinux.org; avvisa
   (o apre la PR dello snapshot) quando un pacchetto di XeeonOS ha una falla
   grave.
5. Logo e grafica (schermata di avvio, sfondo, schermata di login).
6. Installatore grafico (oggi `xctl install-system` testuale).
7. `.xapp`, quando riprende: obiettivo limitato ("xapp 1.0"): app normali
   (GTK, Qt, Firefox, VLC…), le difficili (Steam, Electron) restano Flatpak;
   `xeeonos-applications` su `testing` con poche app di riferimento provate
   a ogni build; poi xapp in stable, feed di aggiornamento firmato, AppStream.

## Idee e decisioni prese (da non rimettere in discussione senza motivo)

- Base Arch con snapshot datato, mkosi, A/B `/usr`, UKI, systemd-boot con
  tre tentativi; niente pacman nell'immagine.
- Solo GPU Intel, AMD e Nouveau.
- NetworkManager; Btrfs su LUKS2 sempre (password spenta = chiave vuota).
- App: native minime, Flatpak e AppImage per il resto; `.xapp` in pausa
  (estensione opzionale su testing).
- Estensioni: incluse (nell'immagine, Special) o opzionali (scaricate,
  firmate) o da file (non verificate, con avviso).
- Nessuna compatibilità all'indietro necessaria finché si installa da zero.
