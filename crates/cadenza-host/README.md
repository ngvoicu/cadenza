# Host API, versiunea 1

O aplicație, numită aici gazda, pornește `cadenza-acp` și conduce o sesiune cu orice
agent ACP: trimite prompturi, primește ce se întâmplă și răspunde la cererile agentului.
Mesajele sunt aceleași cu sau fără terminal.

Un exemplu complet, numai cu biblioteca standard Python:
[`host.py`](../cadenza-acp/examples/host.py).

```sh
python3 host.py claude "Ce face proiectul acesta?"            # fără terminal
python3 host.py --beside claude "Ce face proiectul acesta?"   # omul vede și poate scrie
```

## Pornirea

| Comandă | Canalul |
|---|---|
| `cadenza-acp --headless` | stdin și stdout. Pe stderr apar numai mesaje pentru om. |
| `cadenza-acp --host SOCKET` | un socket Unix pe care ascultă gazda, iar Cadenza se conectează la el. Terminalul rămâne al omului. Pune socketul într-un folder la care ai acces numai tu. |

Canalul poartă [JSON-RPC 2.0](https://www.jsonrpc.org/specification), câte un mesaj pe
linie, în UTF-8. Gazda trimite numai cereri cu `id`, iar Cadenza trimite răspunsuri și
anunțuri. Un câmp necunoscut este o eroare, nu este ignorat.

Un proces ține o singură sesiune. Codul de ieșire este 0 după `close` sau după ce omul
închide, 1 dacă sesiunea nu a putut începe sau agentul s-a oprit, 2 dacă `start` este greșit.

## O sesiune întreagă

Gazda scrie rândurile cu `→`. Rezultatul lui `start` este prescurtat.

```text
→ {"jsonrpc":"2.0","id":1,"method":"start","params":{"protocol":1,"agent":{"name":"claude"},"cwd":"/proiect"}}
← {"jsonrpc":"2.0","id":1,"result":{"session":"…","applied":[],"fingerprint":"…","settings":[…]}}
→ {"jsonrpc":"2.0","id":2,"method":"release"}
← {"jsonrpc":"2.0","id":2,"result":{}}
→ {"jsonrpc":"2.0","id":3,"method":"prompt","params":{"text":"Repară testul"}}
← {"jsonrpc":"2.0","id":3,"result":{"turn":1}}
← {"jsonrpc":"2.0","method":"turn","params":{"turn":1,"state":"began","by":"host","text":"Repară testul"}}
← {"jsonrpc":"2.0","method":"request","params":{"request":"2","kind":"permission","to":"host","options":[…]}}
→ {"jsonrpc":"2.0","id":4,"method":"answer","params":{"request":"2","option":"allow"}}
← {"jsonrpc":"2.0","method":"message","params":{"turn":1,"by":"agent","text":"Gata."}}
← {"jsonrpc":"2.0","method":"turn","params":{"turn":1,"state":"ended","ending":"finished"}}
→ {"jsonrpc":"2.0","id":5,"method":"close"}
```

`start` deschide sesiunea și spune ce s-a aplicat. **Niciun prompt nu ajunge la agent, nici
al omului, până la `release`.**

## Ce poate cere gazda

| Metodă | Parametri | Efect |
|---|---|---|
| `start` | [mai jos](#start) | pornește agentul și deschide sesiunea |
| `release` | `accept`: cerințe | permite prompturile. În `accept` numești cerințele `given` pe care le-ai verificat tu. |
| `prompt` | `text`, `files` | începe o tură și întoarce numărul ei. `files` sunt căi, relative la `cwd`. |
| `cancel` | | oprește tura |
| `answer` | `request` și cel mult unul dintre `option`, `content`, `way` | [răspunde la o cerere](#cererile-agentului) |
| `set` | `setting`, `value` | schimbă o setare, după `id` sau după `model`, `effort`, `mode`. Răspunde după ce agentul confirmă. |
| `close` | | încheie sesiunea și oprește agentul |

Nu există coadă de prompturi: cu o tură în curs, `prompt` răspunde `busy`.

### `start`

| Câmp | Conținut |
|---|---|
| `protocol` | `1` |
| `agent` | `{"name": "claude"}`, cu un nume din [listă](../../README.md#agenți), sau `{"command", "args", "env"}` pentru altă comandă ACP |
| `cwd` | folderul de lucru, cale absolută |
| `servers` | serverele MCP ale gazdei, după nume, în forma din [`mcp.json`](../../README.md#servere-mcp) |
| `policy` | [ce are voie sesiunea](#politica) |
| `session` | `{"id", "fingerprint", "need"}`, ca să continui o sesiune anterioară |

Răspunsul conține `session`, `agent` (`name`, `version`), `takes_images`, `applied`,
`fingerprint` și `settings`. Dacă agentul cere autentificare, cererea sosește înaintea
răspunsului la `start`, deci gazda trebuie să citească anunțurile și cât așteaptă.

## Politica

Fără `policy`, agentul se poartă ca de obicei. Tot ce ceri este obligatoriu, dacă nu
adaugi `"need": "preferred"`. O cerință obligatorie care nu se poate îndeplini oprește
pornirea, cu motivul, înainte de orice prompt.

```json
{
  "system_prompt": {"mode": "override", "text": "…"},
  "model": {"value": "furnizor/model", "locked": true},
  "effort": {"value": "high", "need": "preferred"},
  "commands": {"allow": ["compact"]},
  "tools": {"allow": {"host": ["read"]}, "ask": {"host": ["write"]}},
  "inherit": {},
  "requests": {"permissions": "host", "forms": "refuse", "sign_in": "terminal"},
  "on_disconnect": "end"
}
```

| Câmp | Înseamnă |
|---|---|
| `system_prompt` | `append` adaugă la instrucțiunile agentului, `override` le înlocuiește |
| `model`, `effort`, `mode` | valoarea, scrisă ca la agent. Cu `locked`, omul nu o poate schimba, iar gazda poate, cu `set`. |
| `commands` | singurele comenzi `/` ale agentului care trec |
| `tools` | singurele unelte ale sesiunii, pe servere. `allow` rulează fără întrebare, `ask` întreabă de fiecare dată. |
| `inherit` | ce rămâne de la om: `settings`, `project`, `servers`. Dacă `inherit` lipsește, rămân toate. Cu `{}` nu rămâne niciuna. Autentificarea rămâne mereu. |
| `requests` | cine răspunde la permisiuni, formulare și autentificare: `terminal`, `host` sau `refuse`. Implicit răspunde terminalul, iar fără terminal gazda. |
| `on_disconnect` | `end` închide sesiunea când gazda dispare. `refuse`, numai lângă terminal, îl lasă pe om să continue, iar ce era pentru gazdă se refuză. |

### Raportul

Fiecare element din `applied` are `requirement`, `need`, `source` și, când e ceva de știut, `detail`.

| `source` | Cine spune că este așa | Ajunge pentru o cerință obligatorie |
|---|---|---|
| `cadenza` | clientul o impune singur | da |
| `agent` | agentul a confirmat valoarea sau anunță că știe cerința | da |
| `profile` | a fost cerută în felul propriu al agentului, pe versiunea testată | da |
| `given` | a fost transmisă, dar nimic nu arată că are efect | numai dacă o numești în `release` |
| `none` | nu este îndeplinită | nu, `start` eșuează cu `unmet` |

Serverele gazdei sunt mereu `given`, fiindcă agenții nu spun când un server nu a pornit.
Gazda vede singură dacă agentul i-a cerut lista de unelte, și trimite `release` după aceea:
Qwen 0.21.10 deschide sesiunea înainte să se lege de servere, iar un prompt trimis imediat
pleacă fără uneltele lor.

### Ce se poate cere fiecărui agent

| Cerință | Agenți |
|---|---|
| `commands`, `inherit.servers`, `requests` | toți |
| `model`, `effort`, `mode` | cei care anunță setarea |
| `system_prompt` cu `append` | Claude, Codex |
| `system_prompt` cu `override` | Claude, OpenCode 2.6.7 |
| `tools`, `inherit.settings`, `inherit.project` | OpenCode 2.6.7 |

La OpenCode, `inherit` fără `settings` oprește toate skill-urile, fiindcă ale omului nu se
pot lăsa deoparte separat. Pe altă versiune, cerințele rezolvate prin profil sunt `none`, deci
pornirea se oprește. Cu `"need": "preferred"` profilul se aplică, dar fără confirmare.

### Reluarea

O sesiune veche păstrează în ea instrucțiunile cu care a fost făcută. De aceea, când
politica are `system_prompt`, `tools` sau `inherit`, dă înapoi `fingerprint` de la primul
`start`. Dacă se potrivește, cerința `session` este `given`, altfel este `none`. Cadenza nu
salvează nimic, deci amprenta este cuvântul gazdei, nu o dovadă.

### Abaterea

Dacă agentul schimbă singur o setare cu `locked`, gazda primește `drift`. La o cerință
obligatorie tura se oprește, iar prompturile așteaptă un nou `release`, posibil numai
după ce setarea revine la valoarea cerută.

## Ce anunță Cadenza

| Anunț | Conținut |
|---|---|
| `turn` | `turn`, `state` (`began`, `ended`), `by` (`host`, `person`) și `text` la început, `ending` și `why` la sfârșit |
| `message` | `by` (`agent`, `thought`, `person`), `text`, bucată cu bucată, și `id`, dacă agentul îl trimite |
| `notice` | `level`, `text`: ceva pentru om, care nu face parte din răspuns |
| `tool` | `id`, `title`, `status` (`running`, `completed`, `failed`), `only_reads`, `input`, `content`, `places`. Un anunț cu același `id` aduce numai ce s-a schimbat. |
| `plan` · `commands` · `usage` · `settings` | lista întreagă, de fiecare dată |
| `subagent` · `between` | un subagent și ce face · un mesaj între agenți |
| `request` · `request_closed` | o cerere a agentului · cine a închis-o: `host`, `person`, `agent`, `policy` |
| `drift` | `requirement`, `wanted`, `found`, `held` |
| `state` | `records`: stările pe care le primește și terminalul prin OSC 7501 |
| `ended` | ultimul mesaj, cu `failure` dacă a fost o eroare |

`ending` este `finished`, `cancelled`, `token_limit`, `request_limit`, `refused`, `failed`
sau `unknown`. La o sesiune reluată, istoricul poartă `"history": true`. Un câmp fără
conținut lipsește.

### Cererile agentului

| `kind` | Conține | Răspunsul |
|---|---|---|
| `permission` | `tool` și `options`, fiecare cu `id`, `name` și `effect` (`allow_once`, `allow_always`, `reject_once`, `reject_always`) | `option` |
| `form` | `message` și `fields`, fiecare cu `name`, `label`, `takes`, `required`, `choices`, limite și `default` | `content`: valorile, după nume |
| `sign_in` | `message` și `ways`, fiecare cu `id`, `name` și `needs_terminal` | `way` |

Un `answer` fără niciunul dintre ele înseamnă nu: permisiunea se anulează, formularul se
refuză, iar fără autentificare sesiunea nu începe. O metodă cu `needs_terminal` nu merge
prin gazdă. Omul se autentifică o dată în `cadenza-acp` obișnuit.

`to` arată cine răspunde. Primul răspuns valid închide cererea, iar următorul primește
`closed`. Gazda află și de cererile care nu sunt ale ei.

## Erorile

`message` este pentru om. Programul citește `data.reason`:

| `reason` | Când |
|---|---|
| `parse`, `request`, `method`, `invalid` | mesajul este greșit |
| `protocol` | altă versiune a acestui contract |
| `not_started`, `started`, `not_ready` | prea devreme, sau `start` a doua oară |
| `unmet` | o cerință nu este îndeplinită. `data.unmet` spune care și de ce. |
| `failed` | agentul nu a pornit sau nu a deschis sesiunea |
| `refused` | agentul nu a acceptat valoarea |
| `held` | nu ai trimis `release`, sau o abatere a oprit lucrul |
| `busy`, `sign_in`, `gone`, `no_session` | o tură este în curs, lipsește autentificarea, agentul s-a oprit, nu este nicio sesiune |
| `no_images`, `command` | agentul nu primește imagini, comanda nu este permisă de politică |
| `closed`, `not_yours` | cererea este deja închisă, sau răspunde omul la ea |

## Ce nu garantează

- **Ascultarea modelului.** Raportul spune ce a primit agentul, nu ce va face modelul.
- **Cererile auxiliare ale agentului.** Claude, Codex și Qwen trimit singuri cereri scurte,
  cu textul omului și fără promptul gazdei.
- **Izolarea.** O unealtă care rulează comenzi poate ajunge oriunde ajunge omul. Pentru
  izolare pornește `cadenza-acp` într-un sandbox.
- **Configurația administrată de organizație**, care la OpenCode are prioritate.
- **Efectul unei unelte deja pornite** când tura se oprește. Cadenza nu retrimite nimic.

O gazdă care nu mai citește este tratată ca plecată după 64 MiB în așteptare. Windows nu
este încă susținut.
