// Al posto di libnetd_updatable: i conti del traffico in BPF non esistono nel nostro nucleo.
int libnetd_updatable_init(const char *c) { (void)c; return 0; }
int libnetd_updatable_tagSocket(int s, unsigned t, unsigned u, unsigned r) { (void)s; (void)t; (void)u; (void)r; return 0; }
int libnetd_updatable_untagSocket(int s) { (void)s; return 0; }
