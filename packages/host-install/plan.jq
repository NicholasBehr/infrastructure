def valid($pattern): type == "string" and test($pattern);
def disk: valid("\\A/dev/disk/by-id/[A-Za-z0-9][A-Za-z0-9._+-]*\\z");
def disks($n): type == "array" and length == $n and all(.[]; disk);
def size: valid("\\A[1-9][0-9]*[MG]\\z");
if length != 1 then error("expected one plan") else .[0] end
| if ((del(.ipv6) | keys) == ["controlServer","hostname","id","project","schema","storage","system","uplinkMac"]
      and ((has("ipv6") | not) or (.uplinkMac != null and
          (.ipv6 == "auto" or (.ipv6 | type == "object" and keys == ["address","gateway"]
           and (.address | valid("\\A[0-9a-fA-F:]+/[0-9]{1,3}\\z"))
           and (.gateway | valid("\\A[0-9a-fA-F:]+\\z"))))))
      and .schema == 1 and .project == "test" and (.id | valid("\\A[a-z]([a-z0-9-]{0,61}[a-z0-9])?\\z"))
      and (.hostname | valid("\\A[a-z]([a-z0-9-]{0,61}[a-z0-9])?\\z"))
      and (.uplinkMac == null or (.uplinkMac | valid("\\A[0-9a-f][02468ace](:[0-9a-f]{2}){5}\\z")))
      and (.controlServer == null or (.controlServer | valid("\\A(http://127[.]0[.]0[.]1:8080|https://[a-z0-9][a-z0-9.-]*[a-z0-9])\\z")))
      and (.storage | keys == ["bulk","disk","espSize","fast","layout","sharedMiB","swapSize"]
        and (.espSize | size) and (.swapSize | size)))
  then . else error("expected a schema 1 test installation plan") end
| .storage as $s
| [.id,.system,.hostname,(.uplinkMac // "-"),(.controlServer // "-"),$s.espSize,$s.swapSize,($s.sharedMiB // 0),
   (if .ipv6 == null then "-" elif .ipv6 == "auto" then "auto" else .ipv6.address + " " + .ipv6.gateway end)] +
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
