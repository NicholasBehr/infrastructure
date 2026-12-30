def valid($pattern): type == "string" and test($pattern);
def disk: valid("\\A/dev/disk/by-id/[A-Za-z0-9][A-Za-z0-9._+-]*\\z");
def disks($n): type == "array" and length == $n and all(.[]; disk);
def size: valid("\\A[1-9][0-9]*[MG]\\z");
if length != 1 then error("expected one plan") else .[0] end
| if (keys == ["id","project","schema","storage","system"]
      and .schema == 1 and .project == "test" and (.id | valid("\\A[a-z]([a-z0-9-]{0,61}[a-z0-9])?\\z"))
      and (.storage | keys == ["bulk","disk","espSize","fast","layout","sharedMiB","swapSize"]
        and (.espSize | size) and (.swapSize | size)))
  then . else error("expected a schema 1 test installation plan") end
| .storage as $s
| [.id,.system,$s.espSize,$s.swapSize,($s.sharedMiB // 0)] +
  (if $s.layout == "single" and $s.fast == [] and $s.bulk == []
     and ($s.disk | disk or . == "/dev/sda" or . == "/dev/vda")
     and ((.system == "gateway" and $s.sharedMiB == null) or
          (.system == "incus" and ($s.sharedMiB | type == "number" and . == floor and . > 0 and . <= 2147483647)))
   then [$s.disk]
   elif .system == "incus" and $s.layout == "dedicated" and $s.disk == null and $s.sharedMiB == null
      and ($s.fast | disks(4)) and ($s.bulk | disks(3)) and (($s.fast + $s.bulk) | unique | length == 7)
   then $s.fast + $s.bulk
   else error("invalid host layout") end)
| .[]
