# Uke firmware 3.0.304.0-33

Apply packaging.patch to the spec from Dev source build 11578612 and
idle-dev64.patch to its unpacked Source15. Repack the runtime without
Cargo.lock or build outputs.

First-boot firmware preparation recognizes the 7.3.9-64 Dev kernel with
source 717f7d6c8fd26d3c066f936101b8c2011391cbf2. CDSP must be offline,
the pogo driver unbound and FastRPC inactive. All existing firmware
integrity checks and the 7.3.9-60 profile remain in place.
