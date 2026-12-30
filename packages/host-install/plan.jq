def valid($pattern): type == "string" and test($pattern);
def disk: valid("\\A/dev/disk/by-id/[A-Za-z0-9][A-Za-z0-9._+-]*\\z");
def disks($n): type == "array" and length == $n and all(.[]; disk);
if length != 1 then error("expected one plan") else .[0] end
| if (keys == ["gatewayDisk","id","project","schema","system","zfs"]
      and .schema == 1 and .project == "test" and (.id | valid("\\A[a-z]([a-z0-9-]{0,61}[a-z0-9])?\\z")))
  then . else error("expected a schema 1 test installation plan") end
| if .system == "gateway" and .zfs == null and (.gatewayDisk == "/dev/sda" or .gatewayDisk == "/dev/vda")
  then [.id,.system,"512M",.gatewayDisk]
  elif .system == "incus" and .gatewayDisk == null and
       (.zfs | keys == ["espSize","hddIds","nvmeIds"] and
        (.espSize | valid("\\A[1-9][0-9]*[MG]\\z")) and
        (.nvmeIds | disks(4)) and (.hddIds | disks(3)))
  then [.id,.system,.zfs.espSize,.zfs.nvmeIds[],.zfs.hddIds[]]
  else error("invalid host layout") end
| .[]
