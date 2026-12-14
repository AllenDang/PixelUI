/* Test-only byte accounting for SHM uploads by the disposable native Gallery.
 * Build a preload object under target/; never link it into either Gallery. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

ssize_t pwrite64(int fd, const void *buf, size_t count, off64_t offset) {
  typedef ssize_t (*Write)(int, const void *, size_t, off64_t);
  Write next = (Write)dlsym(RTLD_NEXT, "pwrite64");
  if (!next) {
    errno = ENOSYS;
    return -1;
  }
  ssize_t written = next(fd, buf, count, offset);
  if (written <= 0)
    return written;

  const int saved = errno;
  const char name[] = "/memfd:pixelui-native-shell";
  char link[48], target[96];
  int n = snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
  if (n > 0 && (size_t)n < sizeof(link)) {
    ssize_t length = readlink(link, target, sizeof(target));
    struct stat stat;
    if (length >= (ssize_t)(sizeof(name) - 1) &&
        memcmp(target, name, sizeof(name) - 1) == 0 && fstat(fd, &stat) == 0) {
      char line[112];
      n = snprintf(line, sizeof(line), "shm-upload %zd %lld %lld\n", written,
                   (long long)stat.st_size, (long long)offset);
      if (n > 0 && (size_t)n < sizeof(line))
        (void)write(STDERR_FILENO, line, (size_t)n);
    }
  }
  errno = saved;
  return written;
}
