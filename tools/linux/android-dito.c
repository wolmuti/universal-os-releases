/* Le app Android si aspettano un dito, non un puntatore che passa sopra ai pulsanti senza premere: molte
 * perdono il primo clic se prima ricevono quel movimento. Questa libreria, caricata prima di GTK, crea
 * spento il rilevatore del passaggio. Non usa la libreria C, cosi' vale anche con quella di Alpine. */
extern void *dlsym(void *, const char *);
#define SUCCESSIVA ((void *)-1L)

void *gtk_event_controller_motion_new(void) {
    static void *(*crea)(void);
    static void (*fase)(void *, int);
    if (!crea) {
        crea = (void *(*)(void))dlsym(SUCCESSIVA, "gtk_event_controller_motion_new");
        fase = (void (*)(void *, int))dlsym(SUCCESSIVA, "gtk_event_controller_set_propagation_phase");
    }
    void *c = crea();
    if (c && fase) fase(c, 0 /* GTK_PHASE_NONE */);
    return c;
}
