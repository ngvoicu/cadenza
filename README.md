# Cadenza

**Un singur terminal pentru orice agent ACP, cu aceleași taste și aceleași instrumente.**

`cadenza-acp` este un client de terminal pentru agenți
[ACP v1](https://agentclientprotocol.com/protocol/v1/initialization). Îi spune
terminalului ce face agentul prin
[OSC 7501](https://www.superlogical.com/rex/docs/build/program-status), revizia
0.4. [Ce am verificat, cu ce agenți și de ce un client propriu](EVALUARE.md) ·
[Ce se poate cere fiecărui agent, și cum stă lângă Hydra și acpx](COMPATIBILITATE.md)

```sh
cargo run                          # alegi dintre agenții instalați
cargo run -- devin                 # sau alt agent cunoscut, vezi mai jos
cargo run -- -- my-agent acp       # orice altă comandă ACP
cargo run -- devin --resume ID     # continuă o sesiune; la ieșire clientul scrie comanda întreagă
```

| Tastă | Efect |
|---|---|
| Enter · Ctrl+J | trimite · linie nouă |
| / | deschide meniul de comenzi. Tab completează, Esc îl închide. |
| @ · Ctrl+V | [atașează](#fișiere-și-imagini) un fișier din proiect · imaginea sau fișierele din clipboard |
| Ctrl+F | [caută](#căutare-și-copiere) în conversație |
| Shift+Tab · Ctrl+T | trece la următorul nivel de effort · la următorul mod |
| Ctrl+L | deschide lista de modele |
| Tab | mută tastele între ciornă și cererea agentului |
| Ctrl+O | arată tot ce au scris și au schimbat instrumentele, sau doar esențialul |
| ↑ ↓ · Enter | alege · confirmă. La permisiuni nimic nu este ales dinainte. |
| Esc | oprește tura sau renunță la întrebare |
| ↑ ↓ · rotiță · PgUp PgDn | derulează conversația. Într-o ciornă cu mai multe linii, ↑ ↓ mută întâi cursorul. |
| Ctrl+P · Ctrl+N | aduce o cerere anterioară · următoare |
| Ctrl+C | oprește tura, golește ciorna, apoi iese |

O cerere a agentului preia tastele numai dacă ciorna este goală și nu ai un meniu sau
o căutare deschisă.

## Comenzi

| Comandă | Efect |
|---|---|
| `/model` · `/effort` · `/mode` | alege modelul, nivelul de gândire, modul de lucru |
| `/copy` | copiază un răspuns sau codul din el |
| `/new` · `/resume` · `/quit` | sesiune nouă · o sesiune anterioară · ieșire |

`/model swe 2.1` deschide lista filtrată, iar `/effort high` schimbă direct.
Modul se schimbă cu `/mode` sau cu Ctrl+T, și la agenții care își anunță
modurile în forma mai veche a protocolului, cum face Grok.

Celelalte setări ale agentului au câte o comandă cu numele lor. În listă apar
numai comenzile pe care agentul le poate îndeplini, iar valorile afișate sunt
cele confirmate de el.

În același meniu sunt comenzile agentului. Dacă una are numele unei comenzi a
clientului, se scrie cu două bare: `//model` ajunge la agent ca `/model`.

`/resume` cere agentului celelalte sesiuni din folderul curent și refolosește
`session/load`. Istoricul primit se afișează, dar nu schimbă starea. Dacă
sesiunea nu se deschide, clientul arată motivul și nu creează alta în loc. Un
agent care nu poate încărca sesiuni nu primește cererea deloc.

Unii agenți redeschid o sesiune în alt mod decât cel în care ai lăsat-o, uneori
unul care le permite mai mult, fără să spună. De aceea comanda scrisă la ieșire
poartă și modul: `cadenza-acp codex --resume ID --mode agent`. Clientul îl pune la
loc și verifică răspunsul agentului înainte să plece prima cerere. La fel face când te întorci cu
`/resume` la o sesiune părăsită în același proces. Dacă modul de dinainte nu este
cunoscut sau nu poate fi pus la loc, clientul arată modul de acum și nu trimite
nimic până nu îl accepți sau alegi altul.

O sesiune părăsită nu mai apare în cea nouă. Ce mai spune agentul în ea, sau
subagenții ei, nu se afișează, iar cererile întârziate se anulează.

## Căutare și copiere

Ctrl+F caută în conversația deschisă, și în istoricul unei sesiuni reluate, și
în cod, fără să țină cont de majuscule. Pornește de la ce vezi pe ecran în sus.
Enter sau ↑ merge la potrivirea dinainte, ↓ la următoarea, iar titlul arată a
câta este. Esc sau Ctrl+C închide căutarea și lasă ciorna și cursorul cum erau. Căutarea
vede ce este afișat: Ctrl+O arată tot ce au scris instrumentele, ca să poată fi
căutat.

`/copy` listează răspunsurile agentului, de la ultimul, și fiecare bloc de cod
din ele. `/copy rust` arată numai codul Rust. Se copiază textul original, cu
taburile și liniile lui, fără culori și fără rupturile de la marginea
ecranului. Dacă nu se poate scrie în clipboard, clientul spune de ce. Pe Linux
cu X11, textul copiat dispare odată cu clientul dacă nu rulează un manager de
clipboard.

## Fișiere și imagini

`@` la început de cuvânt deschide lista fișierelor din folderul curent, fără
cele ignorate de git. Orice parte din cale le găsește, cu spații și diacritice.
Enter sau Tab atașează fișierul ales. O adresă de e-mail sau un text lipit nu
atașează nimic.

Ctrl+V atașează imaginea din clipboard, ca `[image 1]`, sau fișierele copiate
în Finder. Pe macOS, Cmd+V lipește numai text, fiindcă atât trimite terminalul.

Sub ciornă scrie ce se trimite. Un atașament ține de numele lui din text:
Backspace după nume îl șterge întreg, iar atașamentul pleacă odată cu el.
Ctrl+P aduce cererea anterioară cu tot cu atașamente.

| Ce atașezi | Ce primește agentul |
|---|---|
| Un fișier | un link (`resource_link`). Îl citește singur, cu instrumentele și permisiunile lui. |
| O imagine PNG, JPEG, GIF sau WebP | imaginea însăși, dacă anunță că primește imagini |

Dacă un fișier a dispărut sau agentul nu primește imagini, clientul spune care
este problema, nu trimite nimic și păstrează ciorna. Imaginile pleacă la
mărimea lor. Clientul nu le micșorează și nu cunoaște limitele modelelor.
[Ce au făcut agenții reali cu ele](EVALUARE.md#fișiere-și-imagini-22-decembrie).

## Agenți

| Nume | Ce pornește |
|---|---|
| `agy` | Google Antigravity, `agy acp --process-per-session` |
| `claude` | Claude Code, prin adaptorul `claude-agent-acp` |
| `codex` | Codex, prin adaptorul `codex-acp` |
| `devin` | `devin acp --process-model in-process` |
| `grok` | `grok --no-auto-update agent stdio` |
| `kimi` | Kimi Code, `kimi acp` |
| `muse` | `muse acp` |
| `opencode` | `opencode acp` |
| `qwen` | Qwen Code, `qwen --acp` |
| `vibe` | `vibe-acp` |

Claude Code și Codex nu vorbesc singure ACP. Adaptoarele cer Node.js și le
instalezi tu:

```sh
npm install -g @agentclientprotocol/claude-agent-acp
npm install -g @agentclientprotocol/codex-acp
```

Dacă programul unui agent lipsește, `cadenza-acp` spune care și se oprește. Nu
instalează nimic singur. Fiecare adaptor vine cu propria copie a agentului.
Ca să folosească programul instalat de tine, setează `CLAUDE_CODE_EXECUTABLE`
sau `CODEX_PATH`. Adaptoarele de azi cer cel puțin Claude Code 2.1.327 și Codex
0.166.0. Dacă adaptorul și programul nu se potrivesc, clientul arată eroarea
adaptorului, cu motivul.

**Autentificarea** rămâne a agentului. Când o cere, alegi tu metoda; nimic nu
este ales dinainte. Dacă metoda este o comandă a agentului, clientul îi lasă
terminalul până se termină, apoi revine la conversație și la ciornă.

[Ce am verificat cu fiecare și pe ce versiuni](EVALUARE.md#cinci-agenți-noi-cu-furnizor-simulat-22-decembrie)

### Configurațiile rămân ale tale

Cadenza nu modifică agenții instalați și nici configurațiile lor, personale sau ale proiectului:
`AGENTS.md`, `CLAUDE.md`, `QWEN.md`, `settings.json`, `config.toml` și cele asemenea. Nu le creează,
nu le editează, nu le înlocuiește și nu le șterge, nici măcar temporar. Nu instalează acolo hooks,
skill-uri sau extensii. Regula este valabilă pentru orice agent, și pentru cei adăugați de acum
înainte.

Lucrează numai prin ACP, prin argumente și variabile de mediu date procesului pornit, prin servere
MCP date sesiunii și, la nevoie, printr-un folder temporar al ei. Ce ar cere modificarea
configurației originale este raportat ca indisponibil, cu motivul.

Agentul își scrie singur istoricul, autentificarea și fișierele de stare, ca atunci când îl pornești
direct. Dacă alegi în terminal un răspuns permanent, de tipul „permite mereu”, unii agenți îl scriu
în setările proiectului. O aplicație care conduce sesiunea nu primește asemenea răspunsuri.

[Ce am comparat, pe fiecare agent](EVALUARE.md#configurațiile-originale-23-decembrie)

### Agenții tăi

Pe ai tăi îi adaugi în `~/.config/cadenza/agents.json`. Dacă `XDG_CONFIG_HOME` este setat,
fișierul stă acolo, în `cadenza/agents.json`:

```json
{
  "agents": {
    "lucru": { "command": "my-agent", "args": ["acp"], "env": { "MY_AGENT_PROFILE": "lucru" } }
  }
}
```

Apoi `cadenza-acp lucru` îl pornește, iar lista de la pornire îl arată dacă
este instalat. Un nume deja cunoscut, de exemplu `devin`, pornește ce scrii tu.
`args` și `env` pot lipsi. Fișierul se citește la pornire, iar o greșeală în
el oprește pornirea, cu motivul exact.

## Servere MCP

Serverele din `~/.config/cadenza/mcp.json` ajung la orice agent pornești, pe
lângă ale lui. Dacă `XDG_CONFIG_HOME` este setat, fișierul stă acolo, în
`cadenza/mcp.json`. Exemplu cu un browser și cu un server la distanță:

```json
{
  "mcpServers": {
    "browser": { "command": "npx", "args": ["-y", "@playwright/mcp@0.0.88", "--headless", "--isolated", "--output-dir", "/tmp/cadenza-browser"] },
    "docs": { "url": "https://example.com/mcp", "headers": { "Authorization": "Bearer …" } }
  }
}
```

Fără `--headless` browserul are fereastră. Un program primește opțional `env`.
O cale relativă, ca `./bin/server`, pornește de la folderul curent. Valorile se
trimit exact cum sunt scrise, fără înlocuirea variabilelor. Lista se citește la pornire, iar agentul o
primește la fiecare sesiune nouă sau reluată. Conversația începe cu numele
serverelor date agentului.

Browserul a mers cu Devin, Vibe și OpenCode, iar un instrument de test și cu Grok și Muse.

Muse Code pornește serverele primite numai într-un folder pe care îl consideră de
încredere. Altfel, numele lor apar în conversație, dar instrumentele lipsesc. Ca să
accepți orice folder, adaugă în [`agents.json`](#agenții-tăi) un agent cu
`"command": "muse", "args": ["acp", "--trust-workspace"]`. Muse citește atunci și
regulile, și skill-urile din proiect.

Agentul hotărăște când cere permisiune. Grok preia modul automat din
`~/.claude/settings.json`, dacă acolo `defaultMode` este `auto`, și atunci
poate folosi un instrument fără să întrebe. Muse are un model care aprobă singur
comenzile, și în modul „Ask before unmatched actions”. OpenCode nu întreabă implicit
pentru instrumentele MCP: [regula care îl face să întrebe](EVALUARE.md#opencode-267-22-decembrie).

## Din alt program

O altă aplicație poate porni `cadenza-acp` și poate conduce sesiunea: trimite prompturi,
primește ce se întâmplă și răspunde la cererile agentului. Ea hotărăște ce are voie
sesiunea și află ce s-a aplicat înainte ca vreun prompt să ajungă la agent.

| Comandă | Cum lucrează |
|---|---|
| `cadenza-acp --headless` | fără terminal, prin stdin și stdout |
| `cadenza-acp --host SOCKET` | lângă terminal: omul vede conversația și poate scrie și el, iar aplicația ascultă pe socket |

În conversație, prompturile aplicației sunt marcate cu `[host]`. O cerere la care răspunde
aplicația se vede în terminal, dar nu se poate aproba de acolo.

[Contractul întreg](crates/cadenza-host/README.md). Aceeași sesiune, scrisă numai cu ce vine cu
limbajul: [TypeScript](crates/cadenza-acp/examples/host.ts) ·
[Go](crates/cadenza-acp/examples/host.go) · [Rust](crates/cadenza-acp/examples/host.rs) ·
[Python](crates/cadenza-acp/examples/host.py), care merge și lângă un terminal.

## Aspect

Așezarea în pagină și culorile sunt cele din tema `dark` a lui Pi. Mesajele
omului și instrumentele stau pe fundal colorat, iar starea agentului este pe
linia de deasupra ciornei. Subsolul arată folderul, branch-ul, costul,
contextul, modelul, nivelul de gândire și modul, dacă agentul le trimite.

Răspunsurile agentului sunt Markdown, cu tabele și cod colorat. Linkurile
`http` și `https` se deschid din terminal, prin OSC 8. Dacă textul unui link
arată altă adresă decât cea reală, adresa reală apare lângă el. Linkurile spre
fișiere rămân text.

| Terminal | Cum se deschide un link |
|---|---|
| Cu linkuri OSC 8 | cum cere terminalul, de obicei Cmd+click |
| Terminal-ul Apple | [Cmd+dublu-clic](https://support.apple.com/guide/terminal/trmlshtcts/mac) pe adresa scrisă după fiecare link. Încă neverificat cu clientul. |

O cerere de permisiune arată comanda întreagă sau fiecare modificare, sub calea
completă a fișierului.

## OSC 7501

Clientul întreabă terminalul o singură dată, înainte de a citi tastele. Dacă
nu primește răspuns, nu trimite nicio stare.

| Ce se întâmplă | Înregistrarea sesiunii |
|---|---|
| Sesiunea nu este încă deschisă | niciuna |
| Agentul așteaptă o instrucțiune | `idle` |
| O tură este în curs | `working`, cu pasul din plan sau ultimul instrument în `msg` și cu `progress` din plan |
| Cere o permisiune, pune o întrebare, cere autentificare | `blocked` cu `permission`, `question` sau `auth` |
| Tura s-a încheiat cu `end_turn` | `done`, cu prima linie a ultimului mesaj al agentului |
| Limită atinsă, refuz, eroare, proces oprit | `error`, cu motivul |
| Tura a fost anulată | `idle` |
| Omul apasă o tastă după `done` sau `error` | `idle`. Dacă procesul agentului s-a oprit, rămâne `error`. |
| Clientul se închide | `clear` |

Fiecare subagent anunțat prin [`subagent_update`](https://agentclientprotocol.com/protocol/v1/subagents)
are înregistrarea lui, `agent-1`, iar cei porniți de el stau dedesubt,
`agent-1/agent-2`. Când un subagent așteaptă o permisiune, el este `blocked`,
iar sesiunea rămâne `working`. Esc oprește tura, dar cererea unui subagent
rămâne până îi răspunzi sau până când agentul anunță că l-a oprit și pe el.

Mesajele se deosebesc după `messageId`, iar un
[`notice`](https://agentclientprotocol.com/rfds/session-notices) se vede în
conversație fără să ajungă în `done`. Un agent care nu trimite niciunul din ele,
cum face Kimi când își compactează contextul, poate pune un text de serviciu
înaintea răspunsului.

Între două cereri una după alta clientul trimite `working`. Altfel, două
cereri cu același text ar părea terminalului una singură.

Dacă agentul continuă de la sine după sfârșitul turei, sesiunea rămâne
`done`: ACP v1 nu anunță când se termină o astfel de lucrare.

## Terminalul readuce sesiunea

Un terminal care cunoaște
[OSC 7577](https://www.superlogical.com/rex/docs/build/program-resume), revizia 0.6, poate
porni din nou Cadenza după ce a fost închis sau a căzut. Clientul îi spune comanda întreagă,
cu agentul, sesiunea și modul, și o schimbă când se schimbă ele. Sesiunea revine cu istoricul ei,
fără să trimită vreo cerere. Când ieși tu, comanda este retrasă.

Nu se raportează o sesiune în care nu s-a spus încă nimic și nici una pornită de altă
aplicație: pe aceea o reia aplicația. Comanda conține și argumentele agentului scrise după `--`, iar
terminalul o poate salva, deci nu pune chei în ele. Variabilele de mediu nu se pot transmite. Codul
cu care se semnează rapoartele rămâne numai la Cadenza, agentul nu îl primește.

Rex rulează singur numai comenzile pentru care are o regulă. În `~/.config/rex/init.lua`:

```lua
local word = rex.match.name
rex.set("resume.trust.cadenza", { command = { "cadenza-acp", word, "--resume", word } })
rex.set("resume.trust.cadenza-mode", {
  command = { "cadenza-acp", word, "--resume", word, "--mode", word },
})
```

Regulile sunt pentru `cadenza-acp <agent>`, găsit prin `PATH`. Pornit prin cale, ca la `cargo run`,
clientul raportează calea întreagă și regula trebuie să o conțină. O comandă proprie, scrisă după
`--`, are nevoie de o regulă a ei. Modul se scrie în `command`, ca mai sus: trecut la `flags`,
Rex 1.0.1 l-a luat din comanda cu care fusese pornit clientul, nu din cea raportată.

## Cum este construit

```text
Om ── terminal ── Cadenza ── ACP v1 / stdio ── agent ── model și instrumente
         ▲         │   ▲                         └── servere MCP din lista ta
         └ OSC 7501┘   └── JSON-RPC ── altă aplicație, dacă ea a pornit sesiunea
```

Agentul păstrează autentificarea, execuția instrumentelor și istoricul. Clientul
nu execută instrumente și nu salvează nimic: ID-ul sesiunii apare la ieșire, iar
lista sesiunilor vine de la agent. Fiecare client pornește un singur proces de
agent și la ieșire oprește numai ce a pornit. Comanda agentului și lista de
servere vin numai de la tine sau de la aplicația care a pornit sesiunea, niciodată din
proiectul deschis.

Șase pachete, fiecare construit numai pe cele de deasupra lui:

| Pachet | Rol | Depinde de |
|---|---|---|
| [`cadenza-osc7501`](crates/cadenza-osc7501/src/lib.rs) | protocolul 7501: raportul, interogarea, ce s-a schimbat | `base64` |
| [`cadenza-osc7577`](crates/cadenza-osc7577/src/lib.rs) | protocolul 7577: comanda de reluare, semnată | `base64`, `sha2` |
| [`cadenza-core`](crates/cadenza-core/src/lib.rs) | sesiunea, conversația, întrebările, setările și listele tale, fără ecran și fără ACP | `cadenza-osc7501` |
| [`cadenza-acp-v1`](crates/cadenza-acp-v1/src/lib.rs) | procesul agentului și traducerea din ACP v1 | `cadenza-core` |
| [`cadenza-host`](crates/cadenza-host/README.md) | traducerea dintre JSON-RPC și sesiune, pentru altă aplicație | `cadenza-core` |
| [`cadenza-acp`](crates/cadenza-acp/src/main.rs) | programul: linia de comandă, tastele, ecranul, canalul spre altă aplicație | toate cinci |

În program, `src/platform` conține ce ține de sistemul de operare, iar
`src/tui` ce se vede. `examples/fake_agent.rs` este un agent simulat, iar
`tests/` pornește clientul real într-un terminal care aplică strict
specificația. Testele rulează și exemplele de gazdă, deci cer `python3`, `node` (cel puțin 22.18)
și `go`.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```

Folderul `probe/` încearcă agenții adevărați și pe ceilalți clienți, izolați și fără conturi. Nu face
parte din teste: [cum se reface](COMPATIBILITATE.md#cum-se-reface).

## Încă neimplementat

Windows.
