# Vendored moose-morf (MORF v2)

Patched from Matari-Audio/MORF at `7667889621ad387deb9ea614602ee9bfc30447b1`:
the GPU image atlas is 8192×8192 with a 4096 fallback so large GGD Modern &
Massive artwork at large window sizes no longer overflows the atlas and falls
back to the slow CPU renderer, plus the fork's fallback and image-rect fixes.
