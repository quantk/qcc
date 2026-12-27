import { openImport, openSetup } from "./open";
import { Button } from "@/components/ui/button";

export function SetupSettings() {
  return (
    <div className="flex flex-wrap gap-item">
      <Button variant="outline" onClick={openImport}>
        Import projects…
      </Button>
      <Button variant="outline" onClick={openSetup}>
        Set up again
      </Button>
    </div>
  );
}
