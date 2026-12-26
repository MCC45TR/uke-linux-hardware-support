# SPDX-License-Identifier: MIT
# This check never submits Mesa. The Rawhide workflow owns its build.
select(($tracked | length) == 1 and (.items | length) == 1) |
$tracked[0] as $t | .items[0] |
select(.ownername == "mcc45tr" and .project_dirname == "uke-linux-dev"
  and .chroots == ["fedora-rawhide-aarch64"] and .state == "succeeded"
  and .source_package.name == "uke-mesa" and (.id | type == "number" and . > 0)
  and .id == $t.runtime_id and $t.fedora_source == $src
  and ($t.version | test("^[0-9]+\\.[0-9]+\\.[0-9]+$"))
  and ($src | startswith("mesa-" + $t.version + "-") and endswith(".src.rpm"))
  and ($t.libclc22_evr | type == "string" and length > 0)
  and $clc == ("libclc22-" + $t.libclc22_evr + ".src.rpm")
  and (.source_package.version | startswith($t.version + "-") and test("-[0-9]+\\.fc[0-9]+$"))) |
"uke-mesa tracks \($src) and \($clc) (\(.id))"
