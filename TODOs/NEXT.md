# [DONE] Vista arpeggiatore
Vorrei ristrutturare la vista arp editor.
Ora è semplicemente i tasti della tastiera, mantenendo il layout già visualizzato.
- Vorrei che la vista dei tasti andasse in un "layout speciale", che esiste solo per l'arp editor, dove i tasti non sono sfalsati, sono perfettamente allineati in griglia verticale.
- In questa vista, sono comunque visualizzati TUTTI i tasti della tastiera
- In questa vista, la parte utile dell'arp editor è racchiusa in un bordo di colore accent color un po' più spesso del bordino solito esterno
- Il menu a destra entra automaticamente nell'editor arpeggi (bloccata), poi torna all'ultima sezione dove l'utente era rimasto prima di aprire l'editor

# [DONE] Vista clock
Un cerchio a riempimento progressivo e radiale di colore accent color, messo da qualche parte (es. nello schermino music) mostra l'andamento del clock attuale selezionato (Jack, MIDI o interno)
- ALTGR+Q apre il menu contestuale del clock
- L'attuale selezionatore di clock muoviamolo in qualche sezione più ovvia e naturale per l'utente (potremmo fare un refactoring e muovere molte cose qui...)

# Drum sequencer
Vorrei avere un drum sequencer, sullo stesso stile della vista arpeggiatore
- I pattern si possono editare aprendo la vista drum sequencer mappata al tasto F corrispondente
- Lo schermino MUSIC sotto mostra quale pattern stiamo editando
- I pattern del drum sequencer sono pattern midi
- I pattern sono sovrapponibili e mappabili sul numpad, in una qualunque card
- Sul background del tasto keypad mappato ad un pattern, l'utente può selezionare nome e colore come al solito, ma quando un pattern è attivo, un rettangolo bianco fa fill progressivo del tasto, per rispecchiare lo stato di esecuzione
- Ovviamente il sequencer è sincronizzato al clock che computharp riceve
- È possibile specificare la timebase
- In alto nell'editor compare un numeretto con il beat, nelle celle corrispondenti
- L'ultima fila (F10, 0, P, ò, -) non è una cella, ma un bottone speciale che serve a cambiare strumento (o meglio midi out)
- Computharp nel suo patchbay raggrupperà anche una nuova uscita MIDI: "DrumMachine". Tutto il midi del drum sequencer esce da lì
- Quando un tasto keypad è mappato alla drum machine, il keypad button corrispondente è mappato solo per il player (tastiera) corrispondente, ma se il pattern è mappato da entrambi i players, il pattern e il visualizzatore sul keypad corrispondente si attivano per entrambi. Insomma, la drum machine è condivisa, anche se i pattern possono essere mappati indipendentemente

# Refactor delle voci dei menu
- Si sono aggiunte tantissime funzioni a computharp: dovremmo rivedere
- Mi piacerebbe mettere delle scorciatoie sui tasti della tastiera che si aprono con ALTGR + tasto. Esempio: ALTGR+P cambia play mode, ALTGR+A l'editor arpeggi, etc.

# Advanced arp editor
- Dare all'utente la possibilità di definire un arpeggio con una sequenza-codice alfanumerica, in stile QMIDIARP

# Effetti grafici in background
- Mi piace che le aree trasparenti siano riempite da un effetto grafico
- Ora lo faccio mettendo sotto una finestra (es quella di ProjectM Music Visualizer)
- Potremmo pensare a delle alternative più funzionali
    - Includere ProjectM o altre librerie più leggere direttamente in Computharp
    - Routing di una finestra in background a Computharp, come se fosse quella finestra ma duplicata sotto a Computharp
    - Fare hostare una finestra di KDE X11 direttamente in background a Computharp (è possibile?). Sarebbe ganzo e figo, ed estremamente personalizzabile

# Pitch bend relativo
- Ora l'unica opzione di pitch bend è sul controller XY in senso assoluto: dove piazzi il dito, quello è il valore di pitch bend.
- Potremmo fare un pitch bend relativo: dove piazzi il dito all'inizio del touch (touch attack) quello è il punto zero, da lì parte il pitch bend relativo. Quando lo rilasci torna a zero, immediatamente o con un filino di smoothing (a scelta, ma prima comincerei a implementare il ritorno a zero immediato)

# Inverted Computharp
- Usare il touchpad come se fosse un Linnstrument: mappi la nota in senso assoluto sul touchpad, e i tasti serfono per fare note on/off a diverse intensità

# Renaming e refactoring
- midi out surface cards:
    - Source
        - Mode X -> Controller X
        - Mode Expression -> Controller Y
        - X -> Touchpad X
        - Y -> Touchpad Y
        - Bow speed should be divided into "Touchpad bowing speed" and "Controller bowing speed"
        - Touch area -> Area (divided in "Touchpad area" and "Controller area")
        - Touch distance -> Distance (divided in "Touchpad distance" and "Controller distance")
- Quando premo SEL nel mapping editor, si deve vedere "EDIT" in alto a destra in tutti i tasti editabili, per fare capire che SEL edita

# Font e visualizzazione output
Ah: nello schermino degli output, quello sotto alla tastiera, mostriamo i messaggi che il controller manda. Dovremo ridurre drasticamente l'interlinea, e sfruttare due colonne. Magari anche rendere il font leggermente più piccolo. Pensiamo a un modo per non farli flickerare di brutto (perché arriverano in ordine sparso)...
Vorrei insomma una progressbar per ogni mapping card (+ Velocity). Dammi una mano a pensare a come farlo. Forse se lo facciamo semplicemente "una progressbar per ogni source attiva" il problema è risolto...

Riduciamo anche il fond del menu principale, perché ora molte cose fillano tutto e compare la scrollbar (spesso inutilizzabile), con il risultato che molte cose non si vedono.