# Cadenza · Compatibilitate și comparație

23 decembrie 2026 · macOS 27.0.1, Apple M4 Pro, Node 26.15.1 · Cadenza la `f36973f` · [Folosire și cod](README.md)

Prima parte spune ce poate cere un program fiecărui agent, prin [Host API](crates/cadenza-host/README.md).
A doua pune Cadenza lângă Hydra și acpx, pe aceleași scenarii. Ambele se pot [reface](#cum-se-reface).

## Ce se poate cere fiecărui agent

| Agent și versiune | Prompt adăugat | Prompt înlocuit | Numai uneltele gazdei | Fără setările omului | Fără ale proiectului | Setări anunțate |
|---|---|---|---|---|---|---|
| Claude, adaptor 0.119.2, Claude Code 2.1.355 | `agent` | `agent` | `profile` | `profile` | `profile` | model, efort, mod |
| OpenCode 2.6.7 | nu | `profile` | `profile` | `profile` | `profile` | model, efort, mod |
| Qwen 0.21.10 și 0.31.0 | nu | `profile` | `profile` | `profile` | `profile` | model, mod; efort la 0.21.10 |
| Vibe 3.2.7 | `profile` | nu | `profile` | nu | nu | model, efort, mod |
| Codex, adaptor 2.17.0, Codex 0.179.0 | `agent` | `profile` | nu | nu | nu | model, mod; efort la modelele reale |
| Antigravity 1.6.3 | `profile` | nu | nu | nu | nu | model, efort, mod |
| Grok 2.0.25 | nu | `profile` | nu | nu | nu | model, mod |
| Kimi 2.10.2 | nu | nu | nu | nu | nu | model, mod |
| Devin 3000.18.2 · Muse 1.5.4 | nu | nu | nu | nu | nu | nemăsurate aici |

- `agent` și `profile` sunt cuvintele [raportului](crates/cadenza-host/README.md#raportul): agentul
  anunță că știe cerința, sau ea este cerută în felul lui propriu, încercat pe versiunea din tabel.
- **„Nu”** înseamnă `none`: nu am găsit o cale sigură. O cerință obligatorie oprește atunci pornirea,
  înaintea oricărui prompt. La fel se întâmplă cu un `profile` pe altă versiune decât cea din tabel.
- **La toți agenții**, Cadenza impune singură comenzile `/` permise, serverele omului lăsate deoparte
  și cine răspunde la cereri. Serverele gazdei și sesiunea reluată sunt `given`.
- Un model, un efort sau un mod se poate cere unde agentul anunță setarea. Agentul confirmă valoarea.
- Unele cerințe se cer numai împreună. [Condițiile pe agent](crates/cadenza-host/README.md#ce-se-poate-cere-fiecărui-agent)

### Ce fel de dovadă are fiecare rând

| Agent | Politica, cu agentul adevărat și model simulat | Pe cont sau model real |
|---|---|---|
| Claude | da | politica strictă, [o tură](EVALUARE.md#politica-pe-conturi-reale-23-decembrie) |
| Codex | da | prompt înlocuit, model, efort și mod, [o tură](EVALUARE.md#politica-pe-conturi-reale-23-decembrie) |
| OpenCode | da | fără politică, [mai multe ture](EVALUARE.md#opencode-267-22-decembrie) |
| Antigravity | da | fără politică, [o tură](EVALUARE.md#trei-dintre-ei-cu-conturi-reale-23-decembrie) |
| Grok | da | fără politică, [o tură](EVALUARE.md#muse-și-grok-cu-conturi-reale-23-decembrie), restul oprite de limita contului |
| Vibe | da | fără politică, [prin terminal](EVALUARE.md#reluarea-cu-efecte-22-decembrie) |
| Qwen, Kimi | da | nu, lipsesc conturile |
| Devin | nu, serviciul este închis | fără politică, [ture, permisiune, oprire](EVALUARE.md#conduși-din-alt-program-23-decembrie) |
| Muse | nu, refuză alt furnizor: „Local models are disabled” | fără politică, [ture, oprire, reluare](EVALUARE.md#muse-și-grok-cu-conturi-reale-23-decembrie) |

Pentru fiecare rând cu „da” am citit raportul și apoi cererea ajunsă la model:

- **Martorul**, fără politică: regulile omului au ajuns la toți opt, ale proiectului la toți în afară
  de Grok și Vibe. Comanda proprie a agentului, cerută de model, a rulat la toți opt.
- **Promptul gazdei** a ajuns la model exact unde raportul spune `agent` sau `profile`, și după
  reluarea într-un proces nou.
- **Unde uneltele sunt `profile`**, unealta permisă a rulat, cea nenumită nu, iar comanda proprie nu.
- **Unde setările și proiectul sunt `profile`**, regulile lor nu au mai ajuns la model.
- **Unde uneltele sunt `none`** și gazda le-a cerut cu `"need": "preferred"`, Codex, care avea
  acces deplin în profilul de probă, și Grok au rulat totuși comanda proprie. De aceea `none` nu
  trebuie citit ca „aproape”. La Antigravity și Kimi, care întreabă, Cadenza a refuzat fiecare
  cerere, deci nu a rulat nici unealta permisă.
- **Fișierele** puse în profil și în proiect au rămas la fel, în afară de `$version`, pe care Qwen și-l
  scrie singur, [și fără Cadenza](EVALUARE.md#configurațiile-originale-23-decembrie).

## Cadenza, Hydra și acpx

Cele trei nu urmăresc același lucru:

| | [Cadenza](README.md) | [acpx 0.27.2](https://github.com/openclaw/acpx) | [Hydra 0.1.234](https://github.com/smagnuso/hydra-acp) |
|---|---|---|---|
| Ce este | un client de terminal, pe care îl poate conduce și un program | o comandă și o bibliotecă pentru automatizare | un serviciu care ține sesiunile, cu interfață de terminal |
| Cum îl conduce un program | JSON-RPC la intrare și ieșire, sau printr-un socket lângă terminal | comenzi cu ieșire JSON, sau bibliotecă pentru Node | vorbind ACP cu el, ca un editor |

Am fixat scenariile înaintea rulării. Am adăugat pe parcurs, ca să fie comparația dreaptă, rândul
despre Claude Code și împărțirea acpx în `exec` și sesiune păstrată. Agentul este același program simulat, care notează tot ce
primește. La politica pe Claude Code agentul este cel adevărat, cu model simulat. Totul a rulat izolat,
fără conturi și fără rețea.

| Scenariu | Cadenza | acpx | Hydra |
|---|---|---|---|
| Un prompt trimis de un program | da, cu sfârșitul turei | da, cu sfârșitul turei și cod de ieșire | da, cu sfârșitul turei |
| Refuz automat, agentul oferă „o dată” și „mereu” | „o dată” | „o dată” | „o dată”, prin `cat` |
| Refuz automat, agentul oferă numai „mereu” | anulează cererea | alege **„mereu”** | alege **„mereu”**, prin `cat` |
| Programul decide o permisiune | da | da, prin bibliotecă | da |
| Un model pe care agentul nu îl are | se oprește înaintea promptului, cu lista | la fel | `cat --model` pleacă pe **alt model** și notează numai în jurnal; un editor primește eroare |
| O sesiune pe care agentul o redeschide în alt mod | o trece în modul cerut; fără cerere, spune modul în care este | o trece în modul dinainte | o trece în modul dinainte |
| Un server MCP numai pentru sesiune | da | da | da, și adaugă unul al lui, `hydra-acp-schedule` |
| Prompt și unelte la un agent care nu le știe | se oprește înaintea promptului și spune ce lipsește | trimite promptul, **fără să spună** | nu oferă |
| Prompt propriu și nicio unealtă, la Claude Code | promptul gazdei și nicio unealtă | promptul gazdei și **uneltele lui Claude**, cu `Bash` și `Write` | nu oferă |
| Aceeași sesiune, fără regulile omului și ale proiectului | niciunele, la cerere | fără ale omului, implicit; ale proiectului rămân, nu am găsit o opțiune | nu oferă |
| Programul care conduce dispare în timpul turei | agentul se oprește | `exec`: se oprește. Sesiune păstrată: continuă | continuă, așa este gândit |
| Clientul este oprit forțat în timpul turei | la fel | la fel | la fel |
| Fișiere rămase după o tură | niciunul | `exec`: niciunul. Sesiune păstrată: istoricul, în `~/.acpx` | istoric, jurnale și stare, în `~/.hydra-acp` |
| Timp până cere sesiunea | 33 ms | 201 ms | 635 ms, sau 319 ms cu serviciul deja pornit |
| Memorie în timpul turei, fără agent | 12 MiB | 126 MiB | 257 MiB, în două procese |

**De știut la citire:**

- **Alegerile „mereu” sunt regula documentată a celor două**, nu o eroare. Un agent adevărat poate scrie
  însă regula în fișierele proiectului, cum am [văzut la Claude și Qwen](EVALUARE.md#configurațiile-originale-23-decembrie).
- **Modul la Cadenza** este măsurat prin Host API, unde programul hotărăște. În terminal, Cadenza
  pune singură modul la loc.
- **Uneltele la acpx:** documentația lui spune că `--allowed-tools ""` nu permite nicio unealtă, dacă
  adaptorul știe opțiunea. Modelul le-a primit însă cu ambele adaptoare încercate. `--deny-all` refuză
  ce întreabă agentul, deci contează modul. Adaptorul 0.100.0, pe care îl aduce acpx singur, pornește în
  `default`: Claude a întrebat, iar comanda nu a rulat. Adaptorul 0.119.2 pornește în `auto`: Claude nu
  a întrebat, iar comanda a rulat. Trecut în `default`, nici acolo nu a rulat.
- **Promptul trimis fără să spună:** documentația acpx avertizează că alți agenți ignoră opțiunea.
  Diferența este că programul nu află asta în timpul rulării.
- **Cu adaptorul 0.100.0, Cadenza nu pornește** cu această politică: profilul ei este încercat numai pe
  0.119.2. Este prețul regulii de mai sus.
- **Agentul simulat se oprește** când i se închide intrarea. Un agent care nu face asta ar rămâne după o
  oprire forțată a oricăruia dintre clienți.
- **Timpul și memoria** sunt mediane din 10 porniri, alternate, cu agentul simulat. Un agent adevărat
  adaugă mult mai mult decât diferența dintre clienți.

### Când le-aș alege pe celelalte

Acestea lipsesc din Cadenza. Sunt luate din documentația lor, nu le-am încercat:

- **Hydra:** aceeași sesiune văzută deodată din terminal, editor, browser sau Slack; sesiuni care merg
  mai departe după ce închizi terminalul; legătura cu altă mașină; o coadă de prompturi.
- **acpx:** o bibliotecă pentru Node, fluxuri cu mai mulți pași, același prompt dat mai multor agenți,
  sesiuni cu nume și coadă, reguli de permisiuni într-un fișier.

Cadenza se potrivește când un program trebuie să știe **înaintea primului prompt** ce a acceptat agentul,
sau când un om și un program împart aceeași fereastră. Un raport ca acela de la `start` nu am găsit la
celelalte două.

## Cum se reface

Pentru agenți, scriptul îi ia pe cei instalați și nu consumă nimic:

```sh
cargo build --release
python3 probe/agents.py --cadenza target/release/cadenza-acp
```

Pentru comparație, celelalte două programe se instalează separat:

```sh
npm install --prefix ../rivals --ignore-scripts acpx@0.27.2 @hydra-acp/cli@0.1.234
python3 probe/clients.py --cadenza target/release/cadenza-acp --packages ../rivals
```

Pe macOS sistemul le ține pe toate într-un profil gol, fără rețea și fără acces la setările tale. Pe
alte sisteme numai mediul le desparte, iar acolo nu am rulat probele. Rândul despre Claude Code cere
`claude-agent-acp` în `PATH`.

## Neverificate

- politica pe conturi reale la ceilalți agenți în afară de Claude și Codex, iar la aceștia refuzul,
  oprirea și reluarea sub politică;
- Hydra și acpx cu conturi reale, sesiunile lor partajate, extensiile și fluxurile;
- Linux și Windows.
