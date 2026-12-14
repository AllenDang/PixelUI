/* Unshipped glibc diagnostic: count allocation requests made by the Gallery
 * executable, not requests whose immediate caller is a system shared library.
 * Run only on a disposable native smoke; this does not measure latency or RSS. */
#define _GNU_SOURCE
#include <inttypes.h>
#include <link.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);

static _Atomic uintptr_t begin, end;
static _Atomic uint64_t calls, bytes;

static int main_text(struct dl_phdr_info *info, size_t size, void *user) {
    (void)size;
    uintptr_t *range = user;
    if (info->dlpi_name[0]) return 0;
    for (ElfW(Half) i = 0; i < info->dlpi_phnum; i++) {
        const ElfW(Phdr) *p = &info->dlpi_phdr[i];
        if (p->p_type != PT_LOAD || !(p->p_flags & PF_X)) continue;
        uintptr_t first = info->dlpi_addr + p->p_vaddr;
        uintptr_t last = first + p->p_memsz;
        if (!range[0] || first < range[0]) range[0] = first;
        if (last > range[1]) range[1] = last;
    }
    return 1;
}

__attribute__((constructor)) static void start(void) {
    uintptr_t range[2] = {0, 0};
    dl_iterate_phdr(main_text, range);
    atomic_store_explicit(&begin, range[0], memory_order_relaxed);
    atomic_store_explicit(&end, range[1], memory_order_release);
}

static void account(void *caller, size_t size) {
    uintptr_t pc = (uintptr_t)caller;
    uintptr_t limit = atomic_load_explicit(&end, memory_order_acquire);
    if (pc < limit && pc >= atomic_load_explicit(&begin, memory_order_relaxed) && size) {
        atomic_fetch_add_explicit(&calls, 1, memory_order_relaxed);
        atomic_fetch_add_explicit(&bytes, size, memory_order_relaxed);
    }
}

void *malloc(size_t size) {
    account(__builtin_return_address(0), size);
    return __libc_malloc(size);
}

void *calloc(size_t count, size_t size) {
    if (!count || size <= SIZE_MAX / count)
        account(__builtin_return_address(0), count * size);
    return __libc_calloc(count, size);
}

void *realloc(void *previous, size_t size) {
    account(__builtin_return_address(0), size);
    return __libc_realloc(previous, size);
}

__attribute__((destructor)) static void finish(void) {
    uint64_t requests = atomic_load_explicit(&calls, memory_order_relaxed);
    if (requests)
        dprintf(STDERR_FILENO, "gallery-alloc pid=%jd requests=%" PRIu64 " requested-bytes=%" PRIu64 "\n",
                (intmax_t)getpid(), requests, atomic_load_explicit(&bytes, memory_order_relaxed));
}
