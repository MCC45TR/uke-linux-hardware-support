// SPDX-License-Identifier: MIT
#include <linux/btrfs.h>
#include <linux/magic.h>
#include <stddef.h>
#include <stdio.h>

_Static_assert(sizeof(struct btrfs_ioctl_fs_info_args) == 1024, "Btrfs filesystem ABI");
_Static_assert(offsetof(struct btrfs_ioctl_fs_info_args, max_id) == 0, "Btrfs maximum member ID");
_Static_assert(offsetof(struct btrfs_ioctl_fs_info_args, num_devices) == 8, "Btrfs member count");
_Static_assert(sizeof(struct btrfs_ioctl_dev_info_args) == 4096, "Btrfs member ABI");
_Static_assert(offsetof(struct btrfs_ioctl_dev_info_args, devid) == 0, "Btrfs member ID");
_Static_assert(offsetof(struct btrfs_ioctl_dev_info_args, uuid) == 8, "Btrfs member UUID");
_Static_assert(offsetof(struct btrfs_ioctl_dev_info_args, path) == 3072, "Btrfs member path");
_Static_assert(BTRFS_IOC_FS_INFO == 0x8400941fUL, "Btrfs filesystem information request");
_Static_assert(BTRFS_IOC_DEV_INFO == 0xd000941eUL, "Btrfs device information request");
_Static_assert(BTRFS_SUPER_MAGIC == 0x9123683eUL, "Btrfs filesystem identity");

int main(void) {
    puts("Btrfs root descriptor sizes, offsets and read-only request numbers match the Fedora UAPI");
    return 0;
}
