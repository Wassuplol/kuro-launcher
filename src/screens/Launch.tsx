import { PageFrame } from "../components/PageFrame";
import { LaunchBody } from "../panels/LaunchPanel";

export function LaunchScreen() {
  return (
    <PageFrame
      title="Launch"
      subtitle="A link, an invite or a place id, read before anything starts"
    >
      <LaunchBody />
    </PageFrame>
  );
}
