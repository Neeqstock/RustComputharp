# Freeze della tastiera interna: piano di diagnosi e correzione

## Problema

Sono stati riferiti due blocchi della tastiera integrata durante l'uso di
Computharp. In un episodio venivano premuti molti tasti insieme a numpad `*`.
La tastiera esterna e il resto della sessione inizialmente funzionavano;
successivamente anche il touchpad ha smesso di funzionare. Il tentativo di
passare alla console con `Ctrl+Alt+F3` ha poi provocato un freeze completo.
Anche il tasto di accensione non rispondeva; e' stato necessario rimuovere
la batteria.

Gli episodi potrebbero essere successivi alle modifiche Menu+R/MIDI Clock,
ma la versione effettivamente usata non e' confermata.

Obiettivo: individuare ed eliminare una causa verificabile, non presentare
una semplice via di recupero come soluzione definitiva.

## Evidenze e ipotesi

- Computharp legge le tastiere con evdev **senza acquisizione esclusiva**.
  Non esiste quindi un grab tastiera da rimuovere. Il touchpad invece viene
  acquisito in esclusiva: l'impossibilita' di usarlo come puntatore non basta
  da sola a dimostrare un guasto.
- La modifica Menu+R ha sostituito i thread di lettura tastiera con polling
  nel thread applicativo. Va confrontata con la versione realmente usata.
- `SEL + numpad *` invoca MIDI panic; `*` senza SEL puo' essere un pad
  mappato. Occorre identificare modificatori e mapping attivi nell'episodio.
- Nel journal kernel dell'avvio interessato del 18 dicembre 2026 compaiono
  timeout dell'Embedded Controller dalle 13:34:38 ed errori `clevo_acpi`;
  piu' tardi anche errori NVIDIA. Due avvii precedenti confrontati non
  riportavano questi errori specifici.
- Questi indizi non provano che Computharp abbia causato il blocco, ma la
  correlazione ripetuta con l'app e i tasti simultanei va indagata.
  Non assumere che tastiera, touchpad e GPU abbiano una causa comune.

## Piano

1. **Ricostruire la cronologia**
   - Identificare build usata, orari dei due episodi e sequenza
     tastiera/touchpad/cambio console.
   - Incrociare log kernel ACPI/EC, input, I2C/HID/PS2 e GPU con gli orari
     disponibili. Leggere il journal con `sudo -A` se autorizzato.
   - Distinguere perdita degli eventi musicali del touchpad da normale
     cattura esclusiva; verificare se SEL era premuto e quale card era attiva.
   - Non registrare sequenze di tasti reali o altri dati sensibili.

2. **Analizzare il percorso applicativo**
   - Confrontare apertura, lettura, overflow, errori, refresh e chiusura
     del backend tastiera precedente e attuale, inclusa la libreria evdev.
   - Tracciare tasti simultanei, `*`, `SEL + *`, MIDI panic, scheduler e
     mapping keypad; cercare letture bloccanti, cicli non limitati e stalli.
   - Verificare eventuali operazioni su dispositivi, LED, driver o EC oltre
     alla lettura. Separare operazioni dirette da ipotesi indirette.
   - Valutare alternative non esclusive solo se motivate, esplicitando
     compromessi per KB1/KB2, focus e compatibilita' X11/Wayland.

3. **Test e correzione senza hardware**
   - Simulare raffiche e pressioni simultanee con e senza SEL/`*`,
     ripetizioni, rilasci, overflow, disconnessioni e refresh.
   - Usare input e MIDI finti; verificare assenza di stalli applicativi,
     elaborazione limitata e corretta cessazione delle note.
   - Correggere solo difetti dimostrati con test di regressione. Preservare
     lettura non esclusiva, assegnazioni e comportamento musicale.
   - Eseguire test mirati, build e controllo del diff. I test simulati non
     certificano la risoluzione di un blocco kernel/firmware.

4. **Eventuale verifica reale, da autorizzare separatamente**
   - Preparare un confronto progressivo isolando una variabile alla volta:
     versione/backend, app attiva/inattiva, tastiera interna/esterna.
   - Prevedere backup, lavori salvati, mouse e tastiera esterni, raccolta log
     e criteri di arresto. Non riprodurre intenzionalmente il freeze.
   - Non tentare il cambio TTY come recupero automatico.
   - Eventuali interventi su kernel, moduli o firmware richiedono una
     decisione distinta e non fanno parte della correzione applicativa.

## Limiti e completamento

Nessuna acquisizione o prova su dispositivi reali, avvio dell'app, modifica
JACK o modifica del sistema senza nuova autorizzazione esplicita.
Una via di fuga dal touchpad puo' essere una mitigazione utile, ma non
risolve necessariamente il guasto della tastiera o dell'EC.

La diagnosi deve distinguere fatti, ipotesi e limiti. Se non emerge una causa
verificabile, documentare quanto manca senza dichiarare il problema risolto.
