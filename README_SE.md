# Easy Photo Organizer (epo)

**🇬🇧 [Read in English](README.md)**

Extremt snabb bildsorterare.

Gå igenom stora bildmappar med ett tangenttryck per bild. Bilderna flyttas till
undermapparna `save/` och `delete/` (plus valfria kategorimappar 1–9) i
arbetsmappen. Appen är skriven i Rust (egui) och fungerar på Windows, Linux och macOS.

Appen raderar aldrig något på riktigt: `delete/` är en vanlig mapp som du tömmer själv.

Projektet är en omskrivning från grunden av min befintliga Windows Store-app
med samma namn, som finns att ladda ner från
[Microsoft Store](https://apps.microsoft.com/detail/9nsmb0r66pbb).
Den nya versionen fungerar på flera plattformar (Windows, Linux, macOS) och är byggd för hastighet.

![Enbildsläget](docs/screenshots/single-sv.jpg)

## Funktioner

- **Direkt.** Bilderna avkodas i skärmupplösning på alla processorkärnor och
  förladdas före dig, så nästa bild visas redan när du trycker. Full upplösning
  laddas bara när du zoomar in.
- **En tangent per bild.** `→` sparar, `←` raderar och `1`–`9` skickar till
  egna kategorimappar. Filerna flyttas direkt, och varje steg kan ångras med
  `Ctrl+Z`, även efter en omstart.
- **Du ser alltid vad du just gjorde.** Senast raderade bild visas nere till
  vänster och senast sparade nere till höger, med antalet filer i varje mapp.
- **EXIF direkt:** datum, kamera, objektiv, brännvidd, bländare, slutartid och
  ISO. Zooma och panorera för att kolla skärpan (`Z` = 100 %).
- **Helskärm** (`F11`) döljer allt utom bilden och knapparna.
- **Molnmappar:** filer som bara finns online i Dropbox, Google Drive och
  iCloud laddas ner i förväg.
- **Albumläge** (`K`) för när sorteringen är klar: kopiera de bästa bilderna
  till upp till tio album eller projekt utan att flytta originalen.
- **Filmläge** (`V`) för mobilens videor: gå igenom alla videor i mappen med
  spelare och filmremsa, och skicka var och en till `done/` eller `delete/`,
  eller behåll den.
- Kommer ihåg var du var. Svenska eller engelska efter systemets språk.

### Tre visningslägen

**Enkel** (ovan) är standardläget: en bild i taget, som du sorterar med
piltangenterna eller knapparna under bilden.

**Jämför** (`C`) visar senast sparade bild bredvid den aktuella. Klicka på den
du vill behålla, så hamnar den andra i `delete/`. `B` behåller båda. Bra när du
ska välja den bästa av flera liknande bilder.

![Jämförelseläget](docs/screenshots/compare-sv.jpg)

**Rutnät** (`G`) visar miniatyrer som du kan göra så stora du vill (`+`/`−`,
`Ctrl`+scroll eller reglaget). Markera med klick, `Shift`+klick eller `Ctrl+A`
och spara eller radera hela markeringen på en gång.

![Rutnätsläget](docs/screenshots/grid-sv.jpg)

### Albumläget

När sorteringen är klar vill man ofta plocka bilder ur `save/` till ett
fotoalbum eller ett projekt. Öppna `save/` och tryck `K` (eller **📚 Album** i
toppfältet):

- `→` kopierar den aktuella bilden till det valda albumet, som är en undermapp
  i arbetsmappen. Originalet ligger kvar, och `←` gör ingenting.
- `0`–`9` byter mellan upp till tio album. Trycker du på siffran för en tom
  plats får du ge albumet ett namn. Jobbar du bara med ett projekt använder du
  standardalbumet `0`.
- Bläddra med `↑`/`↓` eller knapparna. Listan till vänster visar alla album
  och hur många bilder de har, och ✔ visar vilka album den aktuella bilden
  redan finns i. I rutnätet kopierar `S` hela markeringen.
- `Ctrl+Z` tar bort kopian igen. Albumen sparas per mapp, och byter du namn på
  ett album byter mappen namn också.

![Albumläget](docs/screenshots/album-sv.jpg)

### Filmläget

Mobilen fylls med korta videoklipp. Tryck `V` (eller **🎬 Film** i toppfältet)
för att gå igenom videorna i mappen. Bilderna visas inte i det här läget, och
videorna visas inte i bildlägena.

- Videorna kommer en i taget i **inspelningsordning**, så att klipp från flera
  mobiler hamnar rätt. iPhones Live Photo-klipp (en kort `.MOV` bredvid en bild
  med samma namn) döljs (kan ändras under ⚙).
- Under spelaren finns en **filmremsa**: klicka eller dra i den för att hoppa
  var som helst i videon. `Mellanslag` spelar och pausar, `←`/`→` hoppar en
  sekund (`Shift`: en bildruta), `J` går 5 s bakåt, `L` spelar snabbare (1×,
  1,5×, 2×) och `M` stänger av ljudet.
- `↓` går till nästa video och frågar först vart den nuvarande ska:
  **`F` Färdig** (till `done/`), **`D` Delete** (till `delete/`) eller
  **`B` Behåll** (den ligger kvar i mappen). Kryssa i "Fråga inte igen" för att
  alltid göra likadant. `F` och `D` fungerar också direkt, utan fråga. `Ctrl+Z`
  flyttar tillbaka.
- `G` visar alla videor i ett rutnät. För musen över en video för att skumma
  igenom den.

**Storyboards** är filmerna du gör, staplade under filmremsan:

- `I` och `O` markerar början och slut på en bit (visas i guld i filmremsan).
  Utan markering används hela videon.
- `1`–`9` lägger biten i storyboard 1–9. En ny storyboard får ett namn, som
  blir filmens filnamn. Tryck flera siffror för att lägga samma bit i flera
  filmer, och `Enter` för att använda den senaste igen.
- Bitar som redan tagits ur en video syns som färgade streck i dess filmremsa,
  och frågan när du går vidare föreslår då **Färdig**.
- `T` ger den valda biten en titel. Dra bitarna för att byta ordning (även till
  en annan storyboard), `Delete` tar bort en, och dubbelklick visar den i sin
  video. Högerklicka för mer.
- Storyboards sparas per mapp, följer med videorna när de flyttas till
  `done/`, och `Ctrl+Z` ångrar varje ändring.
- iPhones HDR-videor visas med rätt färger, och stående videor står upp.

Filmläget behöver det fria programmet [ffmpeg](https://ffmpeg.org). Finns det
inte erbjuder epo sig att ladda ner det (~70–100 MB) till sin egen datamapp
första gången du öppnar filmläget. Inget annat på datorn ändras.

![Filmläget](docs/screenshots/film-sv.jpg)

*Nästa steg:* exportera storyboards i bakgrunden som färdiga MP4-filmer med
mjuka övergångar, datum och titlar.

## Installation

Färdiga program finns under **[Releases](https://github.com/klalle/Easy-Photo-Organizer/releases/latest)**.

### Windows

1. Ladda ner `epo-<version>-windows-x86_64.zip` från [senaste releasen](https://github.com/klalle/Easy-Photo-Organizer/releases/latest).
2. Packa upp och kör `Easy Photo Organizer.exe`. Ingen installation behövs.

Programmet är inte kodsignerat än, så Windows SmartScreen kan varna första
gången. Klicka på **Mer information → Kör ändå**.

### macOS (Apple Silicon och Intel)

1. Ladda ner `epo-<version>-macos-universal.zip` från [senaste releasen](https://github.com/klalle/Easy-Photo-Organizer/releases/latest).
2. Packa upp och flytta **Easy Photo Organizer.app** till *Program*.
3. Appen är inte notariserad av Apple, så första gången **högerklickar** du och väljer
   **Öppna**, och bekräftar. Säger macOS att appen är "skadad" kör du:
   ```sh
   xattr -dr com.apple.quarantine "/Applications/Easy Photo Organizer.app"
   ```

### Linux (x86_64)

1. Ladda ner `epo-<version>-linux-x86_64.tar.gz` från [senaste releasen](https://github.com/klalle/Easy-Photo-Organizer/releases/latest).
2. Packa upp och starta:
   ```sh
   tar -xzf epo-*-linux-x86_64.tar.gz
   ./epo-*-linux-x86_64/epo
   ```
3. Valfritt, för att få programmet i programmenyn med ikon:
   ```sh
   cd epo-*-linux-x86_64
   install -Dm755 epo ~/.local/bin/epo
   install -Dm644 epo.png ~/.local/share/icons/hicolor/256x256/apps/epo.png
   install -Dm644 epo.desktop ~/.local/share/applications/epo.desktop
   ```

Programmet kräver glibc 2.35 eller nyare (Ubuntu 22.04, Debian 12, Fedora 36 eller nyare).

## Bygga från källkod

```sh
cargo run --release -- /sökväg/till/bilder     # eller starta utan argument och välj mapp
```

På Linux behöver ljudutgången ALSA-filerna: `sudo apt install libasound2-dev`.

Testbilder och prestandamätning:

```sh
cargo run --release -- --gen-test-images /tmp/testbilder 500
cargo run --release -- --bench /tmp/testbilder
```

## Tangenter

| Tangent | Funktion |
|---|---|
| `→` / `S` | Spara (flytta till `save/`) |
| `←` / `D` | Radera (flytta till `delete/`) |
| `1`–`9` | Flytta till kategorimapp (⚙ Inställningar) |
| `↑` / `↓` | Bläddra utan att sortera (`PgUp`/`PgDn`, `Home`/`End`) |
| `Ctrl+Z` / `Backsteg` | Ångra, i flera steg och även efter omstart |
| Scroll, `+`/`-`, dra | Zooma och panorera (full upplösning laddas vid behov) |
| `Z` / dubbelklick | 100 % ↔ anpassad · `0`/`Esc` anpassa |
| `C` | Jämför aktuell bild med senast sparade: klick/`←` `→` väljer, `B` sparar båda |
| `G` | Rutnät: klick markerar/avmarkerar, Shift-klick markerar ett intervall, `Space`, `Ctrl+A`, sedan `S`/`D`/`1–9` eller knapparna; `+`/`-` eller Ctrl+scroll ändrar storleken |
| `I` / `T` | Visa/dölj EXIF-info / hörnminiatyrer |
| `K` | Albumläge på/av: `→` kopierar till valt album, `0`–`9` byter album, `←` gör ingenting |
| `V` | Filmläge på/av: `Mellanslag`/`K` spela/paus, `←` `→` spola (`Shift`: en bildruta), `J`/`L` 5 s bakåt/snabbare, `↓` `↑` nästa/föregående video, `F`/`D` till `done/`/`delete/`, `M` ljud av, `G` rutnät; `I`/`O` markera, `1`–`9` lägg i storyboard, `Enter` senaste, `T` titel, `Delete` ta bort bit |
| `F11` / ⛶ | Helskärm utan toppfält (`Esc` lämnar) |
| `F12` / `H` | Prestanda-overlay / hjälp |

I enbildsläget finns också knappar längst ner (Delete, Föregående, Nästa,
Save). Vid hörnminiatyrerna och i inforutan visas hur många bilder som ligger
i `save/` och `delete/`. Knappen 🗁 öppnar arbetsmappen i systemets filhanterare.

## Språk

Gränssnittet visas på svenska om datorns språk är svenska och annars på
engelska. Du kan också välja språk under ⚙ Inställningar. Ett nytt språk läggs till
genom att texterna översätts i `tr!`-anropen (se `src/i18n.rs`). Någon
automatisk översättning finns inte.

## Hastighet

* JPEG avkodas direkt i skärmstorlek: IDCT-skalning 1/2–1/8 (`jpeg-decoder`) och
  sedan exakt SIMD-skalning (`fast_image_resize`). Full upplösning avkodas först
  när du zoomar in.
* En trådpool förladdar 8 bilder framåt och 2 bakåt (ställbart). Prioriteten följer
  bläddringsriktningen, och inaktuella jobb kastas när du hoppar.
* Pixlarna konverteras i arbetstrådarna. GUI-tråden laddar bara upp färdiga
  texturer, med en tidsbudget per bildruta.
* Rutnätet använder EXIF:s inbäddade miniatyr när den har rätt proportioner.

## Molnmappar (Dropbox, Google Drive, iCloud)

Peka ut den lokalt synkade mappen. Att flytta filer till `save/` och `delete/` är
bara en rename, som molnklienten synkar som en flytt. Online-only-filer känns igen
(på Windows via filattribut, på macOS via `SF_DATALESS`) och hämtas i bakgrunden
40 bilder före dig. Knappen **Ladda ner alla nu** hämtar hela mappen. Vill du att
mappen alltid ska finnas lokalt markerar du den som "Tillgänglig offline" i
molnklienten.

## Data

Inställningar och sessioner (ångra-logg och position) sparas i OS:ets konfig- och
datakatalog (`~/.config/epo_rust`, `~/.local/share/epo_rust` på Linux). Inget
skrivs till bildmappen utom undermapparna. Nedladdad ffmpeg hamnar i
datakatalogen och filmremsorna cachas i OS:ets cachekatalog (`~/.cache/epo_rust`
på Linux).
