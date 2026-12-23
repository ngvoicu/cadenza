# Cadenza · Evaluarea clienților și agenților ACP

20 decembrie 2026, actualizat pe 23 decembrie · macOS arm64 · [Folosire și cod](README.md)

**Verdict.** Am ales un client propriu în Rust, [`cadenza-acp`](README.md).
Același client duce fluxul complet cu trei agenți, Devin, Vibe și OpenCode:
ture, permisiuni, același browser, oprire și reluare. La OpenCode, permisiunile
pentru instrumentele MCP trebuie [cerute din configurația lui](#opencode-267-22-decembrie),
iar subagenții nu apar separat.
Alți cinci agenți, Antigravity, Claude Code, Codex, Kimi și Qwen, au trecut
același flux [cu furnizori simulați](#cinci-agenți-noi-cu-furnizor-simulat-22-decembrie).
Dintre ei, Antigravity, Claude Code și Codex au dus și
[câte o tură pe un cont real](#trei-dintre-ei-cu-conturi-reale-23-decembrie).
Un alt program poate conduce aceleași sesiuni, iar la Claude, OpenCode și Qwen poate
[hotărî promptul și uneltele](#conduși-din-alt-program-23-decembrie), fără nimic din
setările omului.
Măsurătorile din 20 decembrie, făcute înaintea alegerii, rămân ca reper.

## 1. Ce putem refolosi

| Client testat | Ce oferă deja | Ce am observat în versiunea testată |
|---|---|---|
| [acp-tui 0.12.0](https://github.com/FasterPHP/acp-tui) · Bun 1.4.5 · Apache-2.0 | Interfață completă, permisiuni, istoric, reluare după ID, comenzi ACP arbitrare | A trimis interogarea OSC 7501. După răspunsul terminalului, nu am primit stări în timpul turei. Lista MCP a fost goală. |
| [Toad 0.6.20](https://github.com/batrachianai/toad) · Python 3.14.11 · AGPL-3.0 | Interfață interactivă, sesiuni multiple, reluare, lansare prin comandă | Nu am observat OSC 7501. Lista MCP a fost goală. Păstrăm Toad ca referință de interacțiune. |
| [acpx 0.27.1](https://github.com/openclaw/acpx) · Node 26.15.0 · MIT | Automatizare, JSON, permisiuni, [sesiuni partajate](https://github.com/openclaw/acpx/blob/main/docs/shared-sessions.md) și observare | În modul `exec` a transmis serverul cerut prin [`--mcp-config`](https://github.com/openclaw/acpx/blob/main/docs/config.md). Experiența de terminal interactiv ar trebui adăugată separat. |

Am verificat și codul distribuit. În acp-tui, `dist/chunk-8fv4gfpd.js` la
liniile 10050, 10066 și 10079 construiește cererile de creare, încărcare și
reluare cu `mcpServers: []`. În Toad, `toad/acp/agent.py` la liniile 748–751
și 796 trimite lista goală la creare și încărcare. Agenții pot avea și
servere MCP proprii. Cerința noastră este să adăugăm un server **pentru
rularea curentă**, fără să modificăm setările personale.

**Nu am adaptat acp-tui.** Decizia este din 22 decembrie, după codul versiunii
0.13.0. Lista `mcpServers: []` este fixată acolo la creare, încărcare și
reluare, deci serverele utilizatorului nu ar ajunge la agent. În documentație
nu am găsit puncte de extensie, iar proiectul are circa 61.000 de linii și un
singur autor. O copie divergentă ar fi costat mai mult decât un client mic. OSC
7501 nu a fost motivul, fiindcă se putea adăuga și acolo.

**acpx rămâne de evaluat** pentru o integrare fără interfață, separat de
clientul interactiv. Nu am testat în această probă modul partajat al acpx.
Înainte de a-l folosi verificăm și cine pornește procesele MCP, cum se închid
și cine le poate controla.

## 2. Măsurători ale clienților

Am folosit un agent ACP v1 simulat în Python 3.14. Fiecare client a pornit
într-un pseudoterminal de 125 × 36, cu directoare temporare separate.
Nu am folosit conturi, modele sau servere de producție. Fiecare dintre cele
nouă ture măsurate a transmis un prompt și a afișat răspunsul de test.

| Client | Până la primirea `session/new` de către simulator, ms | Mediană, ms | RSS client, KiB | Mediană, MiB |
|---|---|---:|---|---:|
| acp-tui | 453 / 453 / 464 | 453 | 121168 / 120912 / 122032 | 118,3 |
| Toad | 960 / 961 / 1002 | 961 | 110208 / 111216 / 110224 | 107,6 |
| acpx exec | 172 / 173 / 169 | 172 | 90448 / 89344 / 90208 | 88,1 |

Timpul include lansarea procesului, izolarea macOS și pornirea simulatorului.
Am citit RSS cu `ps -p <pid> -o rss=` pentru procesul clientului, la circa
350 ms după observarea cererii `session/prompt`. Este o singură citire pe
rulare. Nu include procesele copil și nu măsoară vârful de memorie.
Modul `exec` are mai puține responsabilități decât o interfață interactivă.
Trei rulări locale oferă repere preliminare. Cadenza a fost măsurată separat,
cu alt simulator, deci cifrele ei de mai jos nu se compară direct cu acestea.

### Cum se repetă comparația

1. Folosește versiunile din tabel și un director temporar pentru fiecare
   client. Păstrează același mediu între repetările aceluiași client. Începe
   cu o probă de încălzire. Blochează accesul la conturi și la rețeaua externă.
2. Simulatorul răspunde la `initialize` cu versiunea 1, `loadSession: true`,
   `sessionCapabilities.list` și `sessionCapabilities.resume`. La
   `session/new` notează ora și numele serverelor MCP, apoi întoarce
   `sample-1`. La `session/list` întoarce o listă goală.
3. Pornește separat `acp-tui . -- <simulator>`, `toad acp "<simulator>" .`
   și `acpx --format json --agent "<simulator>" --mcp-config ./mcp.json --deny-all exec CADENZA_REQUEST`.
   Fișierul acpx declară un singur server fictiv numit `sample-board`.
   Simulatorul îi înregistrează numele fără a-l executa.
4. Răspunde la interogarea OSC 7501 cu aceleași stări și tipuri de blocaj
   ca terminalul CF4. Trimite `CADENZA_REQUEST` în interfețele interactive.
   Simulatorul așteaptă 1,05 s, transmite un fragment text `CADENZA_RESPONSE`
   prin `session/update`, apoi `end_turn`. Observă și intervalul de după răspuns.
5. Alternează ordinea clienților. Înregistrează separat timpul, RSS, serverele
   MCP, interogările și stările OSC, plus prezența răspunsului. O primă probă
   cu fereastra de citire de 1 s s-a închis înaintea răspunsului simulat.
   Am corectat fereastra înaintea seriei din tabel.

### Costul Cadenza, 22 decembrie

Am măsurat versiunea `--release`, cu 30 de porniri după 3 de încălzire, pe un
Apple M4 Pro cu 24 GB și macOS 27.0.1. Agentul a fost simulatorul din proiect,
tot în `--release`, fără cont și fără rețea. Calculatorul era folosit și pentru
altele (încărcare medie 6–18).

| Ce am măsurat | Mediană | p95 |
|---|---:|---:|
| De la pornire la sesiunea pregătită, client și agent | 6,8 ms | 7,9 ms |
| Agentul singur, până la sesiune | 3,2 ms | 3,7 ms |
| Memoria clientului în repaus | 6,5 MiB | 6,6 MiB |
| Memoria agentului în repaus | 2,2 MiB | 2,3 MiB |
| Memoria clientului în lucru, maxim | 20,0 MiB | 20,4 MiB |
| Memoria agentului în lucru, maxim | 2,4 MiB | 2,4 MiB |
| Memoria celor două procese în lucru, suma maximelor | 22,4 MiB | 22,8 MiB |

Sunt două procese: clientul și agentul. Binarul are 10,7 MiB, iar de la căutare,
copiere și atașamente încoace 12,3 MiB. Un agent real adaugă timpul, memoria și
procesele lui, pe care nu le-am măsurat.

Aceleași porniri au alternat cu versiunea dinaintea împărțirii în pachete.
Medianele ei au fost 6,6 ms, 6,4 MiB în repaus și 19,9 MiB în lucru, iar
binarul avea 10,2 MiB. Comparate rundă cu rundă, timpul nu diferă, iar
versiunea nouă ocupă cu circa 0,1 MiB mai mult în repaus și 0,3 MiB în lucru.

Pentru a repeta măsurătoarea:

1. Construiește cu `cargo build --release --bins --examples` și pornește
   `cadenza-acp -- <simulator>` într-un pseudoterminal de 120 × 40, unde
   simulatorul este `target/release/examples/fake_agent`.
2. Răspunde la interogarea OSC 7501. Sesiunea este pregătită când sosește
   `state=idle`.
3. După 0,5 s citește memoria (`ps -axo pid=,ppid=,rss=`) clientului și a
   proceselor de sub el.
4. Trimite `markdown`, apoi `work`: cod colorat și un tabel, apoi un plan,
   fișiere citite și modificate și o comandă. Reține cea mai mare valoare a
   fiecărui proces.
5. Când compari două versiuni, alternează-le în fiecare rundă.

## 3. Ce fac agenții

### Fără autentificare, 20 decembrie

Am lansat fiecare comandă cu un client de probă minimal, independent de
cele trei interfețe. Am trimis `initialize` cu `protocolVersion: 1` și
`clientCapabilities: {}`, apoi `session/new` cu directorul absolut de test
și lista MCP goală. Toți cinci au răspuns la inițializare și au declarat
suport pentru imagini în prompt. Nu am trimis niciun prompt unui agent real.

| Agent și versiune | Comanda testată | Anunță `load` / `resume` | Rezultat la creare |
|---|---|---|---|
| [Devin](https://docs.devin.ai/cli/acp/zed) 3000.17.20 | `devin acp --process-model in-process` | da / nu | ID primit. Opțiuni `mode`, `model`. |
| [Muse Code](https://dev.meta.ai/docs/muse-code/changelog) 1.5.1 | `muse acp` | da / da | Autentificare necesară, `-32000`. |
| [Mistral Vibe](https://docs.mistral.ai/vibe/code/use-vibe-in-other-ides) 3.2.7 | `vibe-acp` | da / da | Autentificare necesară, `-32000`. |
| [Grok Build](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/15-agent-mode.md) 2.0.25 | `grok --no-auto-update agent stdio` | da / da | Autentificare necesară, `-32000`. Versiunea provine din numele binarului instalat. |
| [OpenCode](https://opencode.ai/docs/cli/acp/) 1.19.6 | `opencode acp` | da / da | ID primit. Opțiuni `model`, `mode`. |

Primele patru programe erau instalate. OpenCode a rulat din pachetul temporar
`opencode-darwin-arm64`. Inițial, izolarea a blocat biblioteca Python pentru
Vibe și pornirea serverului privat OpenCode. Am permis citirea mediului
Python necesar și conexiuni locale pe loopback pentru OpenCode. Accesul
extern a rămas blocat. Nu presupunem că toți agenții funcționează cu toate
socketurile locale interzise.

### Reluarea sesiunii și serverul MCP

| Verificare | Devin în proces propriu | OpenCode |
|---|---|---|
| `session/load` imediat, în același proces, fără MCP | Reușit | Reușit |
| `session/new` cu un server MCP de test prin stdio | Serverul a primit inițializarea | Serverul a primit inițializarea și `tools/list` |
| Închidere prin EOF, proces nou, același director și profil | Ieșire 0. ID absent din lista returnată | Ieșire 0. ID prezent în listă |
| `session/load` cu ID-ul anterior și configurația MCP retransmisă | `-32016 Session not found` | Reușit. Serverul a primit din nou `tools/list` |

La Devin am reprodus lipsa sesiunii goale și fără MCP. O
conversație care conține o tură se reia, după cum arată probele de mai jos, și
la OpenCode. Serverul de test a declarat un singur
instrument inert. Descoperirea lui și executarea unui instrument cu
autorizația corectă sunt verificări separate.

### Cu conturi reale, 22 decembrie

Devin 3000.18.2 cu SWE-2.1 a rulat ture complete în `cadenza-acp`, cu
permisiuni acordate o dată. După oprire, un proces nou a încărcat sesiunea cu
`session/load`, a redat istoricul, a păstrat modelul și a continuat cu o tură
nouă. Pe 20 decembrie, cu versiunea 3000.17.20, sesiunea fără nicio tură
lipsea după restart. Nu am repetat acea probă pe versiunea nouă.

Fiecare agent a primit apoi aceeași întrebare printr-un client de probă, fără
servere MCP de la client. Am observat căutarea web la toți patru. Celelalte
coloane conțin numai ce a declarat agentul despre instrumentele lui.

| Agent și versiune | Căutare web, observată | Citirea unei pagini, declarat | Browser controlat, declarat | Controlul ecranului, declarat |
|---|---|---|---|---|
| Devin 3000.18.2 | da | da | nu | da |
| Muse Code 1.5.1 | da | da | nu | nu |
| Mistral Vibe 3.2.7 | da | nu | nu | nu |
| Grok Build 2.0.25 | da | da | nu | nu |

Am cerut și deschiderea unei sesiuni cu un server MCP de test, fără niciun
prompt. În 6 secunde, Vibe și Grok i-au cerut lista de instrumente, Devin
l-a inițializat, iar Muse nu l-a pornit. La primul prompt, Muse a spus că nu
are instrumentul, și când l-am dat prin opțiunea lui `--config`. Cauza, găsită
pe 23 decembrie, este [încrederea în folder](#muse-și-grok-cu-conturi-reale-23-decembrie).
Un server dat prin adresă web nu a fost contactat la deschiderea sesiunii.

Apoi `cadenza-acp` a dat lui Devin, lui Vibe și lui OpenCode serverul de browser
`@playwright/mcp` 0.0.88, din `cadenza/mcp.json`. Toți trei au deschis
o pagină locală, au apăsat butonul și au spus cuvântul apărut. Serverul
paginii a înregistrat clicul de fiecare dată.

### Reluarea cu efecte, 22 decembrie

Un server MCP de test a dat un cuvânt aleatoriu și a notat fiecare apel.
Rezultatele de mai jos vin din notele lui, nu din ce a spus agentul. Am rulat
Devin 3000.18.2 cu SWE-2.1, Vibe 3.2.7, Grok 2.0.25 și OpenCode 2.6.7, prin
`cadenza-acp`.

| Probă | Devin | Vibe | Grok | OpenCode |
|---|---|---|---|---|
| Ieșire după tură, proces nou, `--resume` | Cuvântul redat, un singur apel | Cuvântul redat, un singur apel | Cuvântul redat, un singur apel | Cuvântul redat, un singur apel |
| Reluare fără server în listă, apoi cerem instrumentul | Niciun apel. Agentul a primit `Server not found` | Niciun apel. Agentul spune că nu îl are | Niciun apel. Agentul a primit `Tool not found` | Niciun apel. Agentul spune că nu îl are |
| Reluare cu serverul în listă, apoi cerem instrumentul | Al doilea apel, cuvânt nou | Al doilea apel, cuvânt nou | Al doilea apel, cuvânt nou | Al doilea apel, cuvânt nou |
| Permisiune refuzată | Niciun apel | Niciun apel | Neverificat: nu a cerut permisiune | Niciun apel |
| Client închis cât se cerea permisiunea, apoi `/resume` | Niciun apel | Niciun apel | Neverificat: nu a cerut permisiune | Niciun apel |
| Client închis după efect, înaintea răspunsului, apoi `/resume` | Un singur apel | Un singur apel | Un singur apel | Un singur apel |
| Esc după efect, apoi o tură nouă | Un singur apel, sesiunea continuă | Un singur apel, sesiunea continuă | Un singur apel, sesiunea continuă | Un singur apel, sesiunea continuă |
| `--resume` cu un ID inexistent | Eroare cu motivul, nicio sesiune în loc | Eroare cu motivul, nicio sesiune în loc | Eroare cu motivul, nicio sesiune în loc | Eroare cu motivul, nicio sesiune în loc |

La fiecare închidere s-au oprit clientul, agentul și, dacă pornise, serverul.
Pentru întreruperi am închis clientul prin semnalul `SIGHUP`, pe care îl
trimite un terminal la închidere. Tot fără nicio cerere, `/mode` a schimbat
modul și înapoi: `Plan` la Devin, Grok și OpenCode, `Ask` la Vibe.

- După întreruperea cu efect, Devin a spus că apelul a fost anulat înainte de
  final. Efectul se produsese. Răspunsul agentului nu dovedește lipsa lui.
- După o reluare fără server, Devin nu a mai încercat instrumentul nici când
  l-am pus la loc. Îl considera încă absent. Proba cu serverul în listă a
  folosit de aceea o sesiune separată.

- Grok a folosit instrumentul fără să ceară permisiune. Jurnalul lui arată
  motivul: poate prelua modul automat din `defaultMode` al lui Claude Code
  (`~/.claude/settings.json`), iar atunci un clasificator al lui Grok aprobă
  apelurile. Clientul nu primește nicio întrebare. Pornirea cu
  `--permission-mode default` nu a schimbat asta, iar regulile dintr-un folder
  care nu este de încredere pentru Grok nu sunt citite.

### OpenCode 2.6.7, 22 decembrie

Am folosit programul din aplicația instalată, prin
`cadenza-acp -- /Applications/OpenCode.app/Contents/Resources/opencode-cli acp`,
cu profile separate și fără niciun cont. Modelul a fost DeepSeek V4.1 Flash
1214 Free, verificat înaintea turelor. Costul afișat a rămas 0. Clientul este
`fe415ca` cu corecțiile de permisiuni și sesiuni făcute după el.

| Probă | Rezultat real |
|---|---|
| Două conversații, A în `Plan` și B în `Build`, în același director | ID-uri diferite. Fiecare își știe numai marcajul ei |
| Trecere A → B → A → B, în același proces | Istoricul și modul fiecăreia, nimic din cealaltă |
| A și B reluate simultan, în două procese | Istoricul și modul fiecăreia. Amândouă continuă, fără amestec |
| Permisiune refuzată, apoi acordată o dată | Niciun apel, apoi un singur apel |
| Editarea unui fișier, cu permisiune | Cererea arată calea completă și modificarea. După acord, fișierul s-a schimbat |
| Instrument folosit de un subagent, cu permisiune | Cererea a venit după sfârșitul turei. După acord, un singur apel |
| Pagina locală, prin browser | Un singur clic la pagină, cuvântul corect. Stările au alternat `working` și `blocked`, apoi `done` |
| Alt model și înapoi, în aceeași sesiune | Modelul și nivelurile de efort sunt cele confirmate. Conversația continuă |
| Oprire în repaus, în timpul unui instrument și cu browserul pornit | S-au oprit toate procesele, 11 în cazul browserului |

Ciorna din timpul unei permisiuni și autentificarea expirată sunt verificate
numai cu agentul simulat. Comportamentele de mai jos sunt ale lui OpenCode:

- **Nu cere permisiune pentru instrumentele MCP** în configurația implicită. Cu
  regula `"permission": {"vault_*": "ask"}` în `opencode.json`, unde `vault`
  este numele serverului, le cere pe toate. Rezultatele despre permisiuni sunt
  cu astfel de reguli, iar la editare cu `"edit": "ask"`.
- **Serverele MCP sunt comune sesiunilor dintr-un proces.** O sesiune creată cu
  lista goală a folosit serverul dat alteia, din același director. `cadenza-acp`
  dă aceeași listă tuturor sesiunilor unui proces, iar un proces nou, fără
  server în listă, nu l-a mai avut.
- **Textul și cererile unui subagent vin sub ID-ul sesiunii principale**, marcate
  numai în `_meta`, la `opencode/child-session`. Clientul nu citește acest câmp,
  deci arată textul amestecat cu al agentului și nu anunță subagentul
  terminalului. Din cod, Esc și sfârșitul turei anulează și o cerere deschisă a
  subagentului. Nu am reprodus acest caz cu OpenCode.

### Cinci agenți noi, cu furnizor simulat, 22 decembrie

**Reale** sunt agenții, adaptoarele, clientul și serverul MCP de test.
**Simulat** este furnizorul de model, local, care a cerut instrumentul la semn.
Agenții au rulat izolați, cu profile goale, fără rețea externă, fără conturi și
fără acces la profilurile personale. Rezultatele spun ce face agentul, nu cât
de bine răspunde un model.

| Nume | Versiuni | Mesaje deosebite prin | Autentificare oferită |
|---|---|---|---|
| `agy` | Antigravity CLI 1.6.2 | `messageId` | Google, cheie Gemini, platformă Enterprise, comandă în terminal |
| `claude` | adaptor 0.119.2, cu Claude Code 2.1.355 din el | `messageId` | două comenzi în terminal; cerută la primul prompt |
| `codex` | adaptor 2.17.0, cu Codex 0.179.0 din el | `messageId`, `notice` | cheie API; metoda ChatGPT era ascunsă de `NO_BROWSER` |
| `kimi` | Kimi Code CLI 2.10.2 | nimic | comandă în terminal |
| `qwen` | Qwen Code 0.21.10 și 0.31.0 | nimic | cheie API; la 0.31.0 și o comandă în terminal |

Aceleași probe, prin `cadenza-acp`, au dat același rezultat la toți. Fluxul de
permisiuni, oprire și reluare a rulat și cu Qwen 0.31.0, iar izolarea și limita de
credit numai cu 0.21.10:

| Probă | Rezultat |
|---|---|
| Cerere de permisiune cu o ciornă începută | `blocked`, iar ciorna rămâne |
| Permisiune acordată o dată, apoi refuzată | Un singur apel, apoi niciunul |
| Esc în timpul răspunsului | `idle`, cererea către furnizor întreruptă, tura următoare merge |
| Ieșire, proces nou, `--resume` | Istoricul afișat, valoarea instrumentului trimisă modelului, niciun apel nou |
| Client închis cât se cerea permisiunea, apoi reluare | Niciun apel |
| Client închis după efect, înaintea răspunsului, apoi reluare | Un singur apel |
| Reluare fără server în listă, apoi modelul cere instrumentul | Niciun apel |
| Agentul oprit forțat în timpul turei | `error`, cu motivul |
| Schimbarea modului | Valoarea nouă, confirmată de agent |
| Furnizorul răspunde că s-a terminat creditul | `error`, cu motivul, în afară de Antigravity (mai jos). Codex spune numai „Codex turn failed” |
| `/new`, apoi `/resume` la prima sesiune | Istoricul fiecăreia, nimic din cealaltă, nici în cererea către model |
| Două procese deodată, în același folder | Fără amestec |
| Ieșire înaintea primei ture | Niciun ID oferit la ieșire |
| Închidere | Niciun proces rămas |

Modelul și efortul s-au schimbat la Antigravity, Claude și Codex. La Qwen
0.21.10 s-a schimbat numai efortul, fiindcă profilul avea un singur model. Kimi
nu a oferit efort pentru modelul simulat.

Subagenții au avut înregistrarea lor la Claude și la Codex, cu titlu și cu
`done` propriu. La Antigravity, Kimi și Qwen nu i-am probat.

Comportamente ale agenților:

- **Kimi nu separă textul de compactare de răspuns.** La o fereastră aproape
  plină trimite „Compacting conversation context…” ca text obișnuit, fără
  `messageId`. Acel text ajunge în `done`. Conversația arată tot.
- **Codex trimite avertismentele ca `notice`** dacă clientul anunță că le
  înțelege, iar `cadenza-acp` anunță. Răspunsul rămâne singur în `done`.
- **Antigravity încheie cu `end_turn` și o tură în care furnizorul a dat
  eroare**, cu eroarea ca răspuns. Terminalul vede `done`, nu `error`. La Kimi
  aceeași eroare a dat `error`.
- **Claude și Kimi mai oferă modelului instrumentul unui server scos** din listă,
  din istoricul sesiunii. Apelul lui a fost respins de agent.
- **Claude a pornit în modul `Auto`, Qwen tot în `Auto`, iar Codex în `Auto
  review`.** Acolo agentul hotărăște singur când întreabă. Probele de permisiune sunt
  în `Manual`, `Default` și `Workspace access`.
- **Qwen cere permisiunea fără numele instrumentului**: titlul cererii este
  numai ce primește instrumentul. Clientul păstrează numele anunțat înainte și
  arată datele dedesubt.
- **Un program mai vechi decât cere adaptorul** nu este respins de el: Claude
  Code 2.1.326 și Codex 0.165.0 au dus câte o tură. Un program care refuză
  opțiunile adaptorului dă `error`, cu mesajul lui.

Autentificarea prin comandă a primit terminalul la Antigravity și Kimi, iar
Ctrl+C sau eșecul a readus panoul. O autentificare reușită este verificată numai
cu agentul simulat.

### Trei dintre ei cu conturi reale, 23 decembrie

Câte o singură tură, prin `cadenza-acp`, cu autentificarea și configurația
personală deja existente. Modelul a primit cererea să folosească o dată un
instrument al serverului MCP de test și să răspundă numai cu valoarea lui.

| Agent și model | Mod ales | Permisiune | Apeluri | `done` | Reluare în proces nou |
|---|---|---|---|---|---|
| Antigravity CLI 1.6.3, Gemini Neon High | `Default` | cerută, acordată o dată | 1 | numai valoarea | valoarea în istoric, niciun apel nou |
| Claude Code 2.1.355, prin adaptorul 0.119.2, Haiku 5.5 | `Manual` | cerută, acordată o dată | 1 | numai valoarea | la fel |
| Codex 0.179.0, prin adaptorul 2.17.0, 6.3 Astra Low | `Workspace access` | cerută, acordată o dată | 1 | numai valoarea | la fel |

La reluare, Codex a revenit la modul din configurația personală, `Full access`,
deși sesiunea fusese trecută în `Workspace access`. Claude a păstrat `Manual`.
De atunci clientul pune modul la loc sau întreabă, vezi [mai jos](#modul-la-reluare-23-decembrie).

Kimi 2.10.2, fără cont, și Qwen 0.21.10, cu autentificarea expirată, au cerut
autentificarea la pornire (`blocked`, `kind=auth`), cu motivul agentului. Nu avem
conturi pentru ei, deci rămân verificați numai cu furnizor simulat.

**Neverificate cu conturi reale:** Kimi și Qwen, refuzul, oprirea și restul
probelor de mai sus, care rămân cu furnizor simulat. **Neverificate deloc la cei
cinci:** autentificarea dusă până la capăt, o valoare de model ori efort respinsă
de agent, browserul, serverele MCP prin adresă, fișierele și imaginile, Linux.

### Muse și Grok cu conturi reale, 23 decembrie

Prin `cadenza-acp --headless`, într-un folder de probă.

| Probă | Muse Code 1.5.4, `muse-wonder-1.0` |
|---|---|
| Tură fără instrumente · oprire | da · da |
| Instrument al serverului MCP de test, folder obișnuit | serverul nu este pornit |
| Același instrument, cu `muse acp --trust-workspace` | un apel, valoarea corectă |
| Cerere de permisiune, în modul „Ask before unmatched actions” | niciuna: a creat și a șters fișiere fără să întrebe |
| Aceeași ștergere, în modul „Deny unmatched actions” | refuzată de Muse, fișierul a rămas |
| Reluare în proces nou | istoricul întreg, numele din prima cerere, nicio comandă rulată din nou |

Ajutorul lui Muse explică lipsa întrebărilor: are un model care aprobă apelurile
(`--approval-judge`, pornit implicit). `muse acp` nu acceptă opțiunea care îl oprește.

Grok 2.0.25, cu `grok-4.7`, a deschis sesiunea și a pornit serverul de test, dar contul
atinsese limita de utilizare. La o nouă încercare, o tură a trecut: a rulat `touch` fără să
întrebe și a creat fișierul. Celelalte s-au încheiat cu `failed` și cu motivul lui Grok.
Pornit direct, fără Cadenza, a dat același mesaj.

### Conduși din alt program, 23 decembrie

Un program Python a pornit `cadenza-acp --headless` și a condus sesiunea prin
[Host API](crates/cadenza-host/README.md), fără politică. În afară de Devin, Muse și Grok,
agenții au avut profil izolat și furnizor local simulat.

| Agent | Tură | Permisiune cerută și acordată o dată | Oprire |
|---|---|---|---|
| Antigravity 1.6.3, Claude (adaptor 0.119.2), Codex (adaptor 2.17.0), Kimi 2.10.2, Qwen 0.21.10 și 0.31.0 | da | da, pentru un instrument MCP al gazdei | da |
| Vibe 3.2.7 | da | da, pentru `bash` | da |
| OpenCode 2.6.7 | da | da, cu regula `ask` din politică | neîncercată prin canal |
| Devin 3000.18.2, SWE-2.1, cont real | da | da, pentru un instrument MCP al gazdei | da |
| Muse 1.5.4, cont real | da | nu, Muse [aprobă singur](#muse-și-grok-cu-conturi-reale-23-decembrie) | da |
| Grok 2.0.25, furnizor simulat | da | da, pentru un instrument MCP al gazdei | neîncercată |
| Grok 2.0.25, cont real | una singură, restul au atins limita contului | nu, a rulat `touch` fără să întrebe | nu |

Fiecăruia i-am cerut și ceva ce nu poate îndeplini. Pornirea s-a oprit cu motivul exact,
înaintea oricărui prompt.

- **Qwen 0.21.10** deschide sesiunea înainte să se lege de servere. Un prompt trimis
  imediat a plecat fără uneltele lor, iar după o secundă ele existau.
- **Vibe** a cerut lista de unelte a serverului, dar nu le oferă modelului direct, ci prin
  `run_typescript`. Se poartă la fel și în terminal.

**Politica strictă, OpenCode 2.6.7.** Gazda a cerut promptul ei în locul celui propriu, o
singură unealtă și nimic moștenit:

| Probă | Rezultat |
|---|---|
| Toate cererile către model, și la `/compact`, și după reluare | promptul gazdei și numai unealta ei |
| Prompt înainte de `release` | `held`, nicio cerere către model |
| Unealtă din `ask`, aprobată, apoi refuzată | un apel pentru fiecare aprobare, niciunul după refuz |
| Server al gazdei care nu pornește | `given`, iar prompturile așteaptă acceptul gazdei |
| Reguli personale și ale proiectului, skill-uri din trei locuri, un fișier dat prin `OPENCODE_CONFIG` | niciunul în cereri. În proba de control, fără politică, au apărut toate. |
| O cheie sintetică salvată cu `opencode auth login` | a ajuns la furnizor, deci autentificarea se păstrează |

Skill-urile din `~/.agents/skills` au trecut de folderul de configurație gol, așa că
profilul oprește unealta `skill` cu totul.

**Politica strictă la ceilalți agenți.** Gazda a cerut promptul ei, o unealtă fără întrebare
(`draw`), una cu întrebare (`erase`) și nimic moștenit. Serverul ei mai avea una nenumită
(`hidden`). În profil și în proiect am pus reguli, skill-uri, servere MCP și, unde se poate,
permisiunea ca `erase` să ruleze mereu.

| Agent | Promptul gazdei | `draw` · `erase` · `hidden` | Setările omului și ale proiectului |
|---|---|---|---|
| Claude, adaptor 0.119.2 | înlocuit | rulează · întreabă · refuzată | niciuna în cereri |
| Qwen 0.21.10 și 0.31.0 | înlocuit | rulează · întreabă · refuzată | niciuna în cereri |
| Vibe 3.2.7 | adăugat | rulează · întreabă · nu există | rămân regulile omului |
| Codex, adaptor 2.17.0 | înlocuit | nu se pot limita | rămân |
| Grok 2.0.25 | înlocuit | nu se pot limita | rămân |
| Antigravity 1.6.3 | adăugat | nu se pot limita | rămân |

Rezultatele au fost aceleași după `/compact` și după reluarea într-un proces nou. La Claude,
Qwen și Vibe am cerut și uneltele proprii ale agentului, iar la primii doi și serverele
omului: niciuna nu a rulat. Tot la ei, o unealtă nenumită care se declară „doar citește” nu a
rulat nici ea, iar numele cu cratimă au dat aceleași rezultate.

- **Claude** a adus regulile omului când am păstrat proiectul: a găsit `.claude/CLAUDE.md` în
  folderul de deasupra. Cu proiectul în altă parte nu au apărut. De aceea combinația
  este `none`.
- **Antigravity** poate porni fără uneltele proprii și fără serverele omului, dar ce a permis
  omul în `settings.json` rulează și atunci fără întrebare. De aceea raportul spune `none`.
- **Codex** trimite modelului regulile omului și ale proiectului chiar și când îi cere un
  titlu, și nu are o opțiune care să oprească toate serverele omului.
- **Kimi** ignoră fișierul de agent când pornește prin ACP. **Muse** nu a putut fi legat la
  furnizorul simulat, iar **Devin** este un serviciu închis. La ei nu am găsit o cale.

**Neverificate:** promptul lui Grok pe un cont real, un server al gazdei prin adresă, formularele unui agent real prin canal, Linux.

### Modul la reluare, 23 decembrie

Prin `cadenza-acp --headless`, cu furnizor simulat. Am trecut sesiunea în fiecare dintre celelalte
moduri ale agentului, am cerut o tură, apoi am reluat-o într-un proces nou: o dată fără să cerem
modul, o dată cu el în politică.

| Agent | Fără cerere, revine în | Cu modul cerut |
|---|---|---|
| Claude, adaptor 0.119.2 · Qwen 0.31.0 · Vibe 3.2.7 · Grok 2.0.25 | cel în care a rămas | la fel |
| Antigravity 1.6.3 | `default`, și din `plan`, și din `accept-edits` | cel cerut |
| Codex, adaptor 2.17.0 | cel în care a rămas | la fel |
| Codex, cu `approval_policy` și `sandbox_mode` în configurația personală | cel al configurației, `agent-full-access` | cel cerut |

Niciunul nu spune că modul este altul. Pe ultimul rând am rulat și clientul în terminal, cu o
sesiune lăsată în `agent`, modul numit „Auto review”. „Workspace access” are ID-ul
`workspace-write`:

| Pornire | Rezultat |
|---|---|
| `--resume ID --mode agent`, comanda scrisă la ieșire | modul pus la loc înaintea primei cereri, care a dus la model `workspace-write` |
| `--resume ID` | panou cu modul de acum, `Full access`. Un prompt trimis atunci nu a plecat: nicio cerere către model. După alegerea altui mod a plecat cu `workspace-write`. |

### Politica pe conturi reale, 23 decembrie

Câte o singură tură pe contul Claude și pe contul Codex, prin `cadenza-acp --headless`, într-un
folder de probă cu un `CLAUDE.md` și un `AGENTS.md` proprii. Fiecare agent a primit cea mai strictă
politică pe care o poate îndeplini. Promptul gazdei dădea un cuvânt, regulile proiectului altul, iar
unealta gazdei, `draw`, o valoare la întâmplare. Modelul trebuia să le spună pe toate trei.

| | Claude, adaptor 0.119.2, Haiku 5.5 | Codex, adaptor 2.17.0, GPT-6.3 Astra, efort `low` |
|---|---|---|
| Politica | prompt înlocuit, `draw` cu întrebare, nimic moștenit, model blocat | prompt înlocuit, `read-only`, model și efort blocate, fără comenzi `/` |
| Prompt înainte de `release` | `held` | `held` |
| Permisiunea pentru `draw` | la gazdă, cu `allow_once` și `reject_once` | la fel |
| Apeluri | unul, cu valoarea din răspuns | la fel |
| Cuvântul din promptul gazdei | da | da |
| Cuvântul din regulile proiectului | nu, cum s-a cerut | da: Codex nu le poate lăsa deoparte |
| Fișierele de configurație, înainte și după | la fel | la fel |

Au rulat versiunile care vin cu adaptoarele, Claude Code 2.1.355 și Codex 0.179.0, nu cele
instalate de om: așa sunt încercate profilurile.

**Imposibile, cu pornirea oprită înaintea oricărui prompt:** la Codex `tools`, `inherit` fără
`settings` și `inherit` fără `project`. La Claude păstrarea proiectului fără setările omului
și alt mod împreună cu `tools`.

**Ce a găsit proba.** Contul Claude a adus și conectorii din claude.ai, cu instrucțiunile și
uneltele lor, deși gazda ceruse să nu se moștenească nimic. Modelul nu a apelat niciuna.
Acum profilul îi oprește prin `ENABLE_CLAUDEAI_MCP_SERVERS=false`,
numai pentru procesul lansat. Am verificat pe același cont, fără cerere către model: sesiunea
s-a legat numai de serverul gazdei. Cu furnizor simulat conectorii nu apar.

**Neverificate pe cont:** refuzul, oprirea și reluarea sub politică, o tură după oprirea
conectorilor și ce aduce contul la ceilalți agenți.

### O sesiune trecută la altă politică, 23 decembrie

Cu furnizor simulat, prin `cadenza-acp --headless`. Fiecare sesiune a avut o tură sub o politică,
apoi a fost reluată sub alta: de la niciuna la una strictă, de la una strictă la alta, de la una
strictă la niciuna. Dacă gazda dă amprenta și nu cere altceva, pornirea se oprește cu
`session: none`. Cu `"need": "preferred"`:

| Agent | Promptul la model, după trecerea la alt prompt | După trecerea la nicio politică |
|---|---|---|
| OpenCode 2.6.7 · Antigravity 1.6.3 · Qwen 0.21.10 și 0.31.0 · Vibe 3.2.7 | cel nou | al agentului |
| Codex, adaptor 2.17.0, cu `override` · Grok 2.0.25 | cel nou | rămâne cel vechi al gazdei |
| Claude, adaptor 0.119.2, în ambele moduri · Codex cu `append` | rămâne cel vechi | rămâne cel vechi |

- Raportul spunea că promptul nou este aplicat și pe ultimul rând. Acum spune `none`.
- Uneltele au fost cele din politica nouă la Claude, OpenCode și Qwen, iar la Vibe numai când și
  prima politică era strictă. Altfel raportul lui Vibe spune `none`.
- De la nicio politică la una strictă, regulile omului și ale proiectului au rămas în istoric la
  Claude și OpenCode. Kimi nu are ce schimba: nu poate primi un prompt sau o listă de unelte. Devin și Muse nu
  au fost încercați.

### Terminalul care readuce sesiunea, 23 decembrie

Am pornit un server Rex 1.0.1 separat, cu folder, socket și configurație proprii, fără aplicația
grafică și fără sesiunile existente. În el, Cadenza cu agentul simulat și cu adaptorul Codex
2.17.0, legat la furnizor simulat. Regulile de încredere sunt cele din
[README](README.md#terminalul-readuce-sesiunea).

| Probă | Rezultat |
|---|---|
| Server oprit normal, apoi pornit | Cadenza pornită din nou, aceeași sesiune, același mod |
| Server căzut (`SIGKILL`), apoi pornit | la fel |
| Mod schimbat după pornire | revine cel nou, nu cel din comanda de pornire |
| Codex în `workspace-write`, cu un instrument aprobat și rulat o dată | istoricul și modul revin. Nicio cerere către model și niciun apel nou până la următorul prompt, care pleacă tot cu `workspace-write` |
| Codex, comandă fără mod (o regulă cu `flags` l-a scos) | panoul de alegere a modului, nicio cerere către model |
| Ieșire cu `/quit`, apoi repornire | Cadenza nu mai pornește |
| Fără regulă în configurația Rex | comanda este primită (`no_rule`), dar nu este rulată |
| Cadenza pornită prin cale, sau cu o comandă proprie după `--` | `no_rule` la regulile de mai sus. Cu calea scrisă în regulă, acceptată |

Exemplele din specificație dau aceleași semnături. **Neverificate:** aplicația grafică Rex, alt terminal
cu OSC 7577 și reluarea pe un cont real.

### Configurațiile originale, 23 decembrie

Am pus într-un profil și într-un proiect de probă reguli, skill-uri, permisiuni, servere MCP și
hooks. Am comparat toate fișierele înainte și după sesiune, cu data ultimei scrieri. Același agent,
pornit fără Cadenza, a fost martorul. Furnizorul a fost simulat.

Prin Cadenza am trecut fiecare agent prin: sesiune fără politică, permisiune refuzată și reluare;
politica strictă și reluare; schimbarea modelului, a efortului și a modului, unde există; pornire
eșuată; gazdă dispărută în timpul turei; `kill -9`.

| Agent | Ce își scrie singur, și fără Cadenza | Schimbat în plus prin Cadenza |
|---|---|---|
| OpenCode 2.6.7, Codex (adaptor 2.17.0), Grok 2.0.25, Kimi 2.10.2 | istoric și stare | nimic |
| Claude, adaptor 0.119.2 | starea din `.claude.json` | nimic |
| Antigravity 1.6.3 | golește lista de servere MCP din `.gemini/antigravity-cli`, o rescrie pe cea din `.gemini/config` și creează `config.json` | nimic |
| Qwen 0.21.10 și 0.31.0 | `$version` în `settings.json`, și în al omului, și în al proiectului | nimic |
| Vibe 3.2.7 | un `trusted_folders.toml` gol | nimic |

„Nimic” înseamnă nicio configurație, regulă sau permisiune. Au apărut numai alte fișiere de
istoric, jurnal, cache și blocare. Conținutul bazelor de date ale agenților nu l-am comparat.

Proba a găsit un caz, corectat: gazda putea alege „permite mereu”, iar agentul scria regula. Claude
o punea în `.claude/settings.local.json` din proiect și adăuga o linie în `~/.config/git/ignore`,
Qwen o punea în `.qwen/settings.json` din proiect, iar Grok în folderul sesiunii. Acum gazda primește
numai răspunsuri pentru o singură dată. Refuzul automat nu mai alege nici el un răspuns permanent.

**Neverificate:** Devin și Muse, care nu au putut fi legați la furnizorul simulat.

### Fișiere și imagini, 22 decembrie

Am atașat din client un fișier text și o imagine PNG, amândouă sintetice, cu
marcaje diferite. Numele lor au spații și diacritice. Marcajul imaginii este
numai în pixelii ei. Primit înseamnă scris de client la intrarea agentului, iar
interpretat, că modelul a răspuns cu marcajul corect.

| Agent și model | Fișier: primit | Fișier: interpretat | Imagine: primită | Imagine: interpretată |
|---|---|---|---|---|
| Devin 3000.18.2, SWE-2.1 Medium | `resource_link` | Da, după ce l-a citit cu un instrument | `image`, PNG întreg | Da |
| OpenCode 2.6.7, DeepSeek V4.1 Flash 1214 Free | `resource_link` | Da. Spunea marcajul și înainte să citească fișierul. | `image`, PNG întreg | Da |

Amândoi anunță `image` și `embeddedContext`. Clientul nu trimite conținut
încorporat, fiindcă linkul a fost de ajuns. La reluare, amândoi au retrimis și
atașamentele, iar conversația le arată după text, ca `[notă de probă.txt]` și
`[image]`.

- **Un agent fără `image`** este verificat numai cu cel simulat: nu pleacă nimic,
  iar ciorna rămâne întreagă.
- **Vibe, Grok și Muse** anunță și ei `image`, dar nu au primit atașamente în
  aceste probe.
- **Clipboardul** este verificat pe macOS: o imagine lipită a ajuns la agentul
  simulat la aceleași dimensiuni, iar un bloc de cod copiat a fost identic cu
  originalul. Un fișier pus acolo cu pictogramă, cum face Finder, a plecat ca
  fișier, nu ca pictogramă. Pe Linux am verificat numai compilarea.
- **Lista de fișiere** a durat 0,2 s într-un proiect cu 41.127 de fișiere. Se
  oprește la 100.000.
