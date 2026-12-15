// shared library with TLS (general-dynamic). Built twice with -DNAME=a / -DNAME=b and different magic values.
#define CAT_(a, b) a##b
#define CAT(a, b) CAT_(a, b)
__thread long CAT(tls_init_, NAME)[6] = { MAGIC, MAGIC + 1, MAGIC + 2, MAGIC + 3, MAGIC + 4, MAGIC + 5 };
__thread long CAT(tls_zero_, NAME)[40];
long CAT(check_, NAME)(void) {
    long bad = 0;
    for (int i = 0; i < 6; i++) if (CAT(tls_init_, NAME)[i] != MAGIC + i) bad++;
    for (int i = 0; i < 40; i++) if (CAT(tls_zero_, NAME)[i] != 0) bad++;
    for (int i = 0; i < 40; i++) CAT(tls_zero_, NAME)[i] = MAGIC;   /* dirty our own block */
    return bad;
}
