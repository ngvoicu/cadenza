# Cadenza

**Un singur terminal pentru orice agent ACP, cu aceleași taste și aceleași instrumente.**

Draft 0.3 · 22 decembrie 2026 · [Evaluare tehnică și măsurători](EVALUARE.md) · [Folosire și cod](README.md)

| Decizie | Stadiu |
|---|---|
| Produs independent, în `ngvoicu/cadenza` | Stabilit. Nu depinde de alt produs, serviciu sau cont propriu. |
| Strategie de implementare | Client propriu în Rust, în [`crates/`](README.md#cod). [De ce](#de-ce-un-client-propriu). |
| Numele executabilului | `cadenza-acp`. [Un player de muzică](https://github.com/Qi-Zhan/cadenza) folosește deja `cadenza` în ecosistemul Rust. |

## 1. Experiența care justifică produsul

Un dezvoltator lucrează dimineața cu Devin și după-amiaza cu Vibe. Fiecare
vine cu interfața, tastele și setările lui, iar un browser configurat pentru
unul nu există pentru celălalt. În Cadenza alege agentul la pornire și restul
rămâne la fel: editorul, comenzile, permisiunile, istoricul și instrumentele.

În timp ce agentul lucrează, dezvoltatorul scrie următoarea cerere. O
permisiune cerută între timp îi lasă textul și cursorul neatinse și îi arată
exact ce urmează să ruleze. Dacă a trecut în altă fereastră, terminalul știe
că agentul îl așteaptă, fiindcă Cadenza îi spune prin OSC 7501.

A doua zi cere aceeași sesiune. Dacă reluarea eșuează, vede motivul și poate
reîncerca. O cerere care ar fi putut modifica fișiere nu se retrimite automat.

**Criteriul de produs** este ca fluxul complet să funcționeze cu cel puțin
doi agenți prin același client. Un meniu comun de modele și un istoric
vizual există deja în alte produse.

## 2. Ce include prima versiune

- O sesiune activă într-un terminal, cu un singur proces client, fără
  serviciu permanent.
- Un editor cu text pe mai multe linii, lipire, istoric de intrare și
  anulare. Răspunsurile apar progresiv. Apelurile de instrumente, erorile,
  întrebările și cererile de permisiune au reprezentări distincte.
- Selector de agent la pornire. În conversație, `/model`, `/effort` și
  `/mode` controlează opțiunile disponibile. `/resume` încarcă o sesiune
  existentă. Comenzile proprii agentului rămân accesibile. Interfața distinge
  clar comenzile clientului de cele ale agentului când numele coincid.
- O listă proprie de [servere MCP](#5-instrumentele), dată oricărui agent.
- Starea agentului și a subagenților, spusă terminalului prin OSC 7501.

Agentul păstrează autentificarea, execuția instrumentelor, istoricul,
compactarea și strategia de cache.

Fără argumente, clientul arată agenții instalați: cei cunoscuți și cei din
[lista utilizatorului](README.md#agenții-tăi). Toate formele de mai jos
sunt implementate.

```sh
cadenza-acp
cadenza-acp devin
cadenza-acp opencode --resume "$SESSION_ID"
cadenza-acp -- my-agent acp
```

**În afara primei versiuni** rămân orchestrarea de echipe, controlul din alt
program, un catalog propriu de modele, un proxy de inferență, sincronizarea
în cloud, migrarea istoricului între agenți și un browser propriu.
PiCadenza rămâne un proiect separat pentru utilizatorii Pi.

> **Integrări opționale.** Orice program poate porni `cadenza-acp` într-un
> terminal și îi poate citi stările prin OSC 7501, de exemplu ConsensFlow 4.
> Un canal prin care alt program să trimită cereri ar fi o interfață generală
> și o decizie separată.

## 3. Agenți și ordine de lucru

| Agent | Lansare ACP | Verificat în Cadenza, cu contul real | Ce rămâne |
|---|---|---|---|
| Devin | `devin acp --process-model in-process` | Ture, permisiuni, model, server MCP, oprire, reluare | Costul cu agentul real |
| Mistral Vibe | `vibe-acp` | Ture, permisiuni, server MCP, oprire, reluare | Costul cu agentul real, interpretarea consumului |
| Grok Build | `grok agent stdio` | Ture, mod, server MCP, oprire, reluare | O cerere de permisiune. În probe nu a cerut niciuna. |
| Muse Code | `muse acp` | Deschiderea sesiunii. Ture numai cu un client de probă. | Reluare. Versiunea 1.5.1 nu folosește serverele MCP primite. |
| OpenCode | `opencode acp` | Neinstalat | Tot fluxul, cu două sesiuni în același director |

[Rezultatele pe fiecare versiune](EVALUARE.md) delimitează ce am verificat
deja. Promovăm fiecare agent separat după testele reale.

## 4. Arhitectura minimă

```text
Om ── terminal ── Cadenza ── ACP v1 / stdio ── agent ── model și instrumente
         ▲           │                           └── servere MCP din lista ta
         └ OSC 7501 ─┘
```

O singură componentă deține conexiunea cu agentul. La ieșire închide
intrarea standard, acordă timp pentru terminare și curăță doar procesele
proprii. Un serviciu al furnizorului partajat cu alte aplicații rămâne sub
controlul furnizorului.

Clientul folosește [SDK-ul oficial Rust](https://agentclientprotocol.com/libraries/rust)
cu funcția `process` (`agent-client-protocol` 5.10) și
[Ratatui](https://ratatui.rs/) 0.30.2, fără un runtime async separat.
Rezultatul este un singur binar. Fiecare agent își păstrează dependențele.

Codul are [patru pachete](README.md#cod). Nucleul conține sesiunea și
conversația și nu știe nici de ACP, nici de ecran. O versiune nouă a
protocolului sau altă interfață se adaugă lângă el, fără să îl schimbe.

Pentru fiecare agent configurăm executabilul și argumentele separat. Pornim
direct procesul, fără interpolarea textului conversației într-o comandă de
shell. Comanda de lansare vine numai de la utilizator: din linia de comandă sau
din lista lui de agenți. Deschiderea unui
proiect nu instalează programe și nu pornește servere.

Folosim [ACP v1](https://agentclientprotocol.com/protocol/v1/initialization).
Versiunea 2 este în [preview](https://agentclientprotocol.com/protocol/v2/overview).
O excepție în cod pentru un agent cere un comportament observat și un test
care îl reproduce.

### Negocierea funcțiilor

1. Lansăm agentul în directorul ales și negociem `initialize`. Anunțăm
   numai funcții implementate. Nu activăm execuția de comenzi sau accesul la
   fișiere din partea clientului doar pentru a trece inițializarea.
2. Creăm sesiunea sau cerem restaurarea ID-ului indicat și îi dăm serverele
   MCP din listă. Păstrăm separat erorile de tip autentificare, funcție
   nesuportată, limită de utilizare și proces oprit.
3. Identificăm controalele după [categoria ACP](https://agentclientprotocol.com/protocol/v1/session-config-options).
   Pentru `model` păstrăm ID-ul complet, inclusiv providerul. Pentru
   `thought_level` folosim ID-ul returnat de agent, de exemplu `effort` la
   OpenCode sau `reasoning_effort` la Grok, când sunt oferite.
4. După `session/set_config_option` afișăm valoarea confirmată și actualizăm
   lista la `config_option_update`. Dacă noul model pierde o opțiune,
   eliminăm controlul și vechea valoare. Agentul rămâne utilizabil când nu
   există selector de model sau de raționament.
5. Un mod anunțat numai prin câmpul mai vechi `modes`, ca la Grok, este o
   setare la fel ca celelalte și se schimbă prin `session/set_mode`. Dacă
   agentul are și opțiunea, contează opțiunea.

## 5. Instrumentele

Instrumentele vin din două locuri. Agentul le are pe ale lui, de exemplu
căutarea web. Pe celelalte le aduce utilizatorul, ca servere MCP scrise o
singură dată în `~/.config/cadenza/mcp.json`. Cadenza nu execută instrumente.

| Funcție | De unde vine |
|---|---|
| Căutare web | De la agent. Am observat-o la Devin, Muse, Vibe și Grok. |
| Browser controlat | Dintr-un server MCP din listă. |
| Controlul ecranului | De la agent, dacă îl are, sau dintr-un server MCP din listă. |

- Lista folosește forma `mcpServers`, întâlnită și în alte programe.
  [Formatul și un exemplu](README.md#servere-mcp).
- Un program lipsă sau o listă greșită opresc pornirea, cu motivul exact.
  Conversația arată ce servere a primit agentul.
- Un server cu adresă web ajunge numai la agenții care anunță că îl pot
  folosi. Pentru ceilalți, clientul spune ce a lăsat deoparte.
- Lista aparține utilizatorului. Un proiect deschis nu poate adăuga servere.
- Setările proprii ale agentului rămân neschimbate, iar serverele lui
  se adaugă la cele din listă.

## 6. Stări, permisiuni și intervenție

| Ce se întâmplă | Ce vede terminalul |
|---|---|
| Agentul poate primi o cerere | `idle` |
| O [tură ACP](https://agentclientprotocol.com/protocol/v1/prompt-turn) este în curs | `working` |
| E necesar un răspuns uman | `blocked` cu tipul `permission`, `question` sau `auth` |
| A sosit răspunsul final | `done`, apoi `idle` la prima tastă |
| Procesul a dispărut sau tura a eșuat | `error` și o explicație scurtă |

Clientul implementează [OSC 7501](https://www.superlogical.com/rex/docs/build/program-status)
revizia 0.4 și emite stările doar către terminalele care răspund la
interogare. [Corespondența completă](README.md#osc-7501) include
subagenții ACP, fiecare cu înregistrarea lui. Textul agentului se redă ca
text, fără a interpreta secvențe de control încorporate. Anularea cere
`session/cancel` și așteaptă rezultatul turei. O anulare sau o limită atinsă
rămâne distinctă de succes.

O cerere de [permisiune](https://agentclientprotocol.com/protocol/v1/tool-calls)
arată acțiunea, ținta și variantele oferite. Nimic nu este ales dinainte. O
permisiune acordată o dată nu devine permanentă.

## 7. Reluare și izolare

- O sesiune ține de agent, director și ID-ul nativ. Directorul singur nu
  identifică o conversație.
- Folosim [`session/load`](https://agentclientprotocol.com/protocol/v1/session-setup),
  care reface și istoricul din terminal. La reluare agentul primește
  serverele MCP din lista de acum, nu pe cele de la crearea sesiunii.
- Evenimentele istorice nu declanșează comenzi, aprobări sau consum nou.
  Numai utilizatorul poate crea o sesiune înlocuitoare.
- După o întrerupere, agentul poate spune că un instrument nu s-a terminat,
  deși efectul lui s-a produs. Clientul nu are de unde să știe. Istoricul
  arată apelul ca întrerupt, iar efectul se verifică la sursă.
- Clientul nu salvează nimic: ID-ul sesiunii apare la ieșire, iar lista
  sesiunilor vine de la agent. Ciornele stau în memorie.
- Afișăm separat informațiile disponibile despre consum, cost și context. O
  valoare lipsă rămâne necunoscută.
- Unii agenți pot partaja serverele MCP între sesiuni din același director și
  proces, de exemplu [OpenCode](https://opencode.ai/docs/cli/acp/). Pornim un
  proces de agent pentru fiecare client.

## 8. Testele care decid prima versiune

| ID | Probă | Rezultat necesar | Stadiu |
|---|---|---|---|
| T1 | Omul scrie când agentul cere o permisiune | Ciorna și cursorul rămân intacte. | Test automat |
| T2 | Un instrument produce o valoare aleatorie. Repornim după tură și cerem valoarea. | Agentul reia ID-ul și redă valoarea. Instrumentul a rulat o singură dată. | Reușit cu Devin, Vibe și Grok |
| T3 | Întrerupere înaintea primei ture, în timpul ei și după un efect extern | Sesiunea lipsă este vizibilă. Nu apare o conversație înlocuitoare sau o reexecuție automată. | Reușit după efect cu Devin, Vibe și Grok, iar în timpul unei permisiuni cu Devin și Vibe. Fără nicio tură, clientul nu propune reluarea. |
| T4 | Scoatem un server din listă, apoi reluăm sesiunea | Instrumentul lui nu mai poate fi apelat. | Reușit cu Devin, Vibe și Grok |
| T5 | Refuz, permisiune unică, autentificare expirată | Niciun efect după refuz. Autentificarea se face în agent. | Refuzul și permisiunea unică, reușite cu Devin și Vibe. Autentificarea expirată, test automat. |
| T6 | Schimbăm între modele cu și fără variante. Agentul respinge o valoare | Selecția reflectă opțiunile confirmate și păstrează sesiunea. | Test automat. Schimbarea modelului, și pe Devin. |
| T7 | Stări, limită de consum, anulare, text cu secvențe de terminal și proces oprit | Stările provin doar din client. | Test automat. Anularea, și cu Devin, Vibe și Grok. |
| T8 | Același server de browser la doi agenți: deschide pagina, apasă butonul, citește rezultatul | Pagina a primit clicul, iar agentul spune cuvântul apărut. | Reușit cu Devin și Vibe |
| T9 | Închidem terminalul în repaus și sub sarcină | Clientul, agentul și serverele lui se opresc. | Test automat pentru client și agent. Cu Devin, Vibe și Grok s-a oprit și serverul, în timpul unui instrument. |

### De ce un client propriu

Decizie din 22 decembrie 2026, din codul acp-tui 0.13.0. Lista
`mcpServers: []` este fixată acolo în cod la creare, încărcare și reluare,
deci instrumentele utilizatorului nu ar ajunge la agent. Acesta este motivul
principal. În documentație nu am găsit puncte de extensie, iar proiectul are
circa 61.000 de linii și un singur autor. O copie divergentă ar fi costat mai
mult decât un client mic. OSC 7501 nu a fost motivul, fiindcă se putea adăuga
și acolo. Nu am rulat testele de mai sus pe acp-tui.

### Ce rămâne de demonstrat

[Criteriul de produs](#1-experiența-care-justifică-produsul) este îndeplinit
cu Devin și Vibe, în versiunile testate. Păstrarea ciornei în timpul unei
permisiuni este verificată numai automat.

1. **Al treilea agent.** La Grok lipsește o cerere de permisiune, acordată și
   refuzată. Muse are nevoie de reluare, iar OpenCode de tot fluxul.
2. **Costul cu un agent real.** Cu agentul simulat, sesiunea este pregătită în
   6,8 ms, iar clientul ocupă 6,5 MiB în repaus și 20 MiB în lucru, ca mediane
   din 30 de porniri. [Toate cifrele și metoda](EVALUARE.md#costul-cadenza-22-decembrie).
   Rămâne de măsurat întregul arbore de procese cu Devin și Vibe.

Pentru fiecare platformă și agent păstrăm versiunea, configurația fără
secrete și rezultatul fiecărui test. Testele omise, blocate sau neaplicabile
se raportează explicit. Prima țintă este macOS. Linux trece verificarea de
compilare. Windows cere o implementare proprie a terminalului și a opririi
proceselor.
