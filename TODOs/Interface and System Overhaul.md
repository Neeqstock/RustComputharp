# Computharp — Interface and System Overhaul

> *Il computer diventa lo strumento musicale.* Computharp è un tributo all'informatica:
> a sinistra la tastiera di legno, a destra un piccolo terminale che ne è il cervello.

## 1. Visione in una schermata

```text
┌──────────────────────────────────────────────┬─────────────────────────────┐
│  TASTIERA ISO (invariata, legno chiaro      │ ┌────────────────────────┐  │
│  esteso un po' oltre)                        │ │ scala    C maggiore    │  │
│                                              │ │ modo     ionico        │  │
│                                              │ │ layout   Strings 1/3   │  │
│                                              │ │ ─────────────────────  │  │
│                                              │ │ > 1 Pad touchpad       │  │
│                                              │ │   2 Bow touchpad       │  │
│                                              │ │   3 Guitar PMP   ...   │  │
│                                              │ └────────────────────────┘  │
├──────────────────────────────────────────────┴─────────────────────────────┤
│ [XY touchpad  +  ●]  [XY PMP  +  ●]  NOTA ▮ C4   Y █ █ █ █ ▒         X █ █ ▒        │
│ KB1  oct +1  trasp 0        KB2  oct 0  trasp -3                            │
└─────────────────────────────────────────────────────────────────────────────┘
```

Pannello principale in legno chiaro, sfondo esterno nero. Ogni indicatore:
uno schermino nero con testo monospazio. Bordo chiaro solo sul pannello
principale; barre e grafici XY senza bordino esterno.

## 2. Cosa resta, cosa cambia, cosa sparisce

| Elemento attuale | Destino |
| --- | --- |
| Tastiera ISO | **Resta dov'è.** Legno chiaro esteso un po' più in là |
| Indicatore scala | Resta, aggiungendo il **modo** |
| Indicatore "Bow" | Resta, **rinominato "Play mode"** |
| Indicatore Primary/Secondary keyboard (nome dispositivo) | Nomi dispositivo rimossi; restano indicatori compatti **KB1/KB2** |
| Ottava e trasposizione | Restano, **per ogni tastiera** |
| Layout | Resta: nome se è un preset **+ regole H/V** |
| Selettore play mode | **Lista scorrevole** col modo corrente evidenziato |
| PMP input, MIDI IN, mapping, MIDI OUT, guard, deadzone, voci chitarra, ecc. | **Dentro il terminale** (menu annidati) |
| Barre X/Y e livelli attuali | Sostituiti da **visualizzatori XY** + pochi indicatori pinnati |
| Pannelli bianchi pinnati | Rimossi quasi tutti |

**Pinnati per sempre:** X/Y degli output, nota corrente, visualizzatore XY (touchpad e PMP).

**Tastiere assegnate:** le keycap associate a KB1 e KB2 restano illuminate anche
quando non vengono premute, così l'assegnazione fisica si legge a colpo d'occhio.
Mantenere distinguibili i colori di KB1 e KB2 e lo stato di pressione simultanea.

## 3. Il terminale (cuore del progetto)

- Posizione: **a destra della tastiera**.
- Font monospazio **Hack originale 3.003**, incluso nel binario, in tutta la finestra.
  Il font Nerd patchato e' stato sostituito dopo l'audit delle licenze.
- Schermino minimale, senza titolo «Computharp // Console».
- Tutta l'interfaccia si adatta insieme alla dimensione della finestra, senza
  scrollbar per singole aree.
- Il terminale mostra opzioni **numerate** e colorate; si scelgono con il **tastierino numerico**.
- Menu **annidati**; breadcrumb in alto (`computharp › midi › mapping`).
- Tre tipi di campo:
  1. **Azione/scelta**: il numero seleziona e attiva subito; Invio resta disponibile.
  2. **Valore** (numerico/testo): input da tastiera, Invio conferma, Esc annulla.
  3. **Selezione**: frecce ↑↓ (liste) e ←→ (valori/slider), con il valore evidenziato.
- Come in Vim: **Esc** esce dall'interazione/torna indietro. Lo strumento di base **suona come oggi**.

### Menu attuale

```text
1 Play mode    Keyboard · Bow · Pad · Guitar
2 Sound        X output
3 Surface      sensibilita' · smoothing · deadzone · controller · inverti X/Y
4 MIDI out     expression/Y · modulation/X · guard Hz · controller mapping
5 MIDI in      porta · canale · X CC · Y CC · learn · monitor
6 Music        scala · modo · layout preset · regole H/V
7 Mappings     salva · carica · duplica · rinomina · elimina · import/export
8 Keyboard     etichette · profilo fisico · legende · intensita' · schema colori
9 General reset   conferma; conserva i mapping salvati
```

## 4. Modalità e tasti — decisioni prese

Oggi due cose già usano gli stessi tasti:

| Tasto | Uso attuale | Conflitto |
| --- | --- | --- |
| **Esc** | attiva/disattiva cattura touchpad | Diventa il commutatore SUONA/TERMINALE |
| **Tastierino numerico** | scelta radice scala (0–9, /, ., *) | Servirebbe per selezionare le voci del menu |
| **Invio** (principale e numpad) | selettore scale/regole (Invio+nota, Invio+1..6) | Conferma nel terminale |

**Decisione:** due modalità, come Vim. Premere **Esc** commuta SUONA/TERMINALE.

- **SUONA** (default): tastierino e Invio+nota scelgono solo la tonica;
  numpad +/- scorrono i tipi di scala. Il modo diretto si chiama Keyboard.
- **TERMINALE**: il tastierino numerico/frecce/Invio navigano il menu; le note
  restano suonabili.
- Quando si entra in TERMINALE, interrompere la cattura esclusiva del touchpad,
  lasciandolo al sistema operativo. Tornando a SUONA, ripristinare il normale
  comportamento di cattura se la modalità touchpad è selezionata.
- La cattura non è quindi assegnata a Esc come azione separata: Esc commuta
  l'interfaccia, e il rilascio del capture segue la modalità TERMINALE.
- Spostare i selettori scala e le azioni Invio+1..6 nel menu *Musica*, senza
  perdere le scorciatoie finché non è pronta la navigazione equivalente.

## 5. Estetica

- **Schermino nero** per ogni indicatore; legno chiaro nel pannello principale,
  nero all'esterno. I piccoli pannelli non hanno bordino.
- **Barre** come nel riferimento: rettangoli bianchi pieni e separati,
  allineati dentro una cornice sottile bianca su nero, circondata dal legno.
  Solo l'ultimo rettangolo attivo ha opacità progressiva; lo spazio rimanente
  è nero e vuoto. Niente barrette crescenti stile wifi.
- Palette morbida precedente, intensita' regolabile dal nero; schema alternativo
  Neutral (note in scala grigie scure, fuori scala nere). Accento color legno.
- Testo grigio per il secondario; `WARN`/`ERR` sempre testuali, non solo colorati.
- Quadratura netta, bordi sottili, niente effetti CRT.

### Visualizzatore XY

- Fondo nero, **croce `+`** sui valori mediani.
- **Pallino per ogni dito** (multitouch); si spegne quando le dita si alzano.
- Uno per touchpad e uno per PMP; pallino principale bianco. La rappresentazione
  delle bande deadzone resta una possibile rifinitura, non implementata.
- La GUI del touchpad mostra tutti i contatti non palmari; per ora solo il
  contatto primario controlla il suono. PMP mostra un punto, perché il suo
  input attuale fornisce un solo contatto.

## 6. Mapping a preset JSON

- Termine ufficiale: **mapping**.
- Un file JSON per mapping (nome, versione, input e output di ogni play mode, deadzone/sensibilità/smoothing).
- Operazioni: **salva · carica · rinomina · elimina · duplica · esporta/importa**.
- Cartella: `~/.config/computharp/mappings/` (Linux), `%APPDATA%\computharp\mappings\` (Windows).
- Validazione severa e messaggi in terminale; il file corrente `touchpad.conf` va **migrato** (vedi §8) senza perdere le impostazioni.

## 7. Funzioni nuove

1. **Nomi delle note** sui tasti, in alternativa a lettere/numeri.
2. **Simboli centrati** sul tasto (note o altro).
3. **Scale e modi:** maggiore/minore, modi greci (ionico, dorico, frigio, lidio, misolidio, eolio, locrio) e scale etniche/particolari (pentatoniche, blues, armonica/melodica, esatonale, diminuita, bebop, hirajoshi, ecc.). *Elenco completo da definire*.
4. **Multitouch** per touchpad (e PMP se supportato): contatti multipli
   visuali implementati; il comportamento musicale è parcheggiato nelle idee.
5. **Assegnazione tastiere** senza l'indicatore attuale.
6. **Profili fisici e legende** separati: ISO/ANSI/JIS, TKL, 96%, laptop e
   75%; legende nazionali selezionabili senza cambiare la mappatura musicale.
7. **Intensita' colore** regolabile e schema neutro; etichette nere sui tasti
   colorati e chiare nel tema neutro.

## 8. Strategia tecnica (riscrittura quasi completa dell'interfaccia: va bene)

Il core resta; la GUI diventa uno **stato di terminale**.

- `computharp-core`: nessuna dipendenza GUI. Aggiungere un modello pulito di **vista/menu** (albero, selezione, campo in modifica, azioni) **testabile senza finestra**.
- `computharp-gui-iced`: widget del terminale (monospazio, griglia di caratteri), widget XY, barre Unicode, tastiera.
- `computharp` (binario): instrada input, salvataggio, mapping JSON, migrazione settings.
- **Test dell'interfaccia:** navigazione menu, campi invalidi, annulla/conferma, Esc, non regressione dei tasti musicali.
- **Non rompere:** monofonia per riga senza sustain implicito, Drone esplicito,
  superficie condivisa PMP/touchpad, mapping output (CC/pressure/bend), cattura/pausa touchpad.

## 9. Domande aperte

1. Palette e tema: definiti; ulteriori temi restano idee.
2. **Multitouch:** distanza a 2 dita e area convessa a 3+ dita implementate,
   con binding MIDI distinti. La polifonia per contatto resta rinviata.
3. Elenco scale/modi esatto e nomi in italiano o inglese?
4. **Font:** audit svolto e Nerd Fonts sostituito con Hack originale, con notice
   nei pacchetti. Restano i controlli di distribuzione descritti nell'
   [audit](Font%20License%20Audit.md).
5. Windows: touchpad non implementato; [piano dedicato](Windows%20Touchpad%20Plan.md).

## 10. Ordine di lavoro (fasi)

> **Stato:** interfaccia terminale e tastiera riconfigurabile implementate.
> Menu con Play mode, Sound, Surface, MIDI out, MIDI in; Esc commuta; Backspace/0
> indietro, Invio entra; menu Musica (24 scale/modi, layout, regole H/V) fatto;
> lista Play mode in vista; mapping JSON (salva/carica/duplica/rinomina/elimina)
> fatti, incluso import/export JSON da percorsi esterni senza sovrascrittura.
> Menu Tastiera: etichette note e allineamento persistenti; assegnazione
> KB1/KB2 esclusiva e disattivabile; saturazione colori, profili fisici ISO,
> ANSI, JIS, TKL, 96%, laptop e 75%, e legende nazionali selezionabili.
> Gli indicatori ottava/trasposizione e H/V
> sono presenti. Lo schermino in basso a destra mostra l'anteprima contestuale
> delle voci/lista attive, con scorrimento visivo e selezione evidenziata.
> Touchpad XY mostra tutti i contatti non palmari, una linea bianca a 2 dita
> e l'area convessa a 3+ dita. Distanza/area hanno mapping indipendenti;
> le note restano assegnate al contatto primario. Polifonia per dito rinviata.
>
> Aggiornamento: assegnazioni, scala e H/V persistono; reset generale confermato;
> preset musicali, ultima nota MUSIC, schema Neutral e attivazione numerica
> immediata implementati. README e audit font preparati. Collaudo musicale
> affidato all'utente; supporto touchpad Windows pianificato.
> Merge completato: quattro play mode, Touchpad e PMP simultanei con mapping
> separati. Destinazioni condivise: ultimo contatto, con ritorno all'altro al lift.
> Guitar senza sustain implicito; inversioni X/Y per controller persistenti.
> Progressbar senza input grezzi PMP; Device mostra il nome rilevato.
> Backspace/TOUCH: contatto virtuale a velocity 127, soli Note On/Off.
> Numpad *: panic/reset MIDI globale, non disattiva piu' la scala.


1. Definire le decisioni rimanenti del §9 (palette, scale, licenze font e Windows).
2. **Fondamenta del terminale**: font, griglia, barre Unicode, palette; schermata statica a destra della tastiera.
3. **Layout nuovo**: legno esteso, indicatori scala/modo/play mode/layout+H/V, ottava e trasposizione per tastiera.
4. **Menu navigabile** (albero, numerico, Invio, Esc, frecce); spostare **una** sezione completa (MIDI Out) come prova.
5. **Spostare tutte le altre impostazioni** nel terminale e **togliere** i pannelli vecchi.
6. **Visualizzatori XY** (singolo contatto) e indicatori pinnati.
7. **Mapping JSON** (salva/carica) con migrazione da `touchpad.conf`.
8. **Etichette** (nomi note, simboli centrati).
9. **Scale e modi** + etniche.
10. **Multitouch**: visualizzazione di tutti i contatti Linux implementata;
    il comportamento musicale è rinviato alle idee.
11. Rifinitura e documentazione preparate; test automatici e build aggiornati.
    Collaudo reale a cura dell'utente. Prima di pubblicare: chiudere i gate
    dell'audit e verificare un checkout pulito dei sorgenti.

Rischio più alto: le fasi 4–5 (il terminale deve convivere con i tasti musicali). Lo mitighiamo con il modello di menu testabile nel core e con la prova su una sola sezione.

## 11. Idee creative (da valutare)

Tutte le idee precedenti sono raccolte in [Future Ideas](Future%20Ideas.md),
insieme alla proposta di rifacimento Bow e al supporto NITHwebcamWrapper/altri
controller NITH. Non sono funzionalita' gia' implementate.
