# Non-secret desired state. No installation identities, observed GUIDs or credentials.
{
  schema = 1;
  project = "test";
  hosts.vm = {
    system = "incus";
    upgrade = "patch";
    hostname = "lab-virtual";
    install = {
      controlServer = "http://127.0.0.1:8080";
      storage = {
        layout = "single";
        disk = "/dev/sda";
        espSize = "256M";
        swapSize = "1G";
        sharedMiB = 4608;
      };
    };
    budget = {
      cpu = 2;
      memoryMiB = 2048;
      diskMiB = {
        fast = 4352;
        bulk = 256;
      };
    };
  };
  guests.demo = {
    service = "reference";
    name = "demo";
    host = "vm";
    upgrade = "patch";
    cpu = 1;
    memoryMiB = 512;
    rootMiB = 4096;
    volumes = {
      persist.sizeMiB = 128;
      data = {
        pool = "bulk";
        sizeMiB = 128;
      };
    };
    backup = {
      windows = [ "night" ];
      retention.last = 2;
    };
  };
}
