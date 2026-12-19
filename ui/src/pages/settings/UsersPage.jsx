// Settings > Users: each person has their own documents and tablets.
import { BackLink, PageHead } from "../../ui/kit";
import { Users } from "./Users";

export default function UsersPage() {
  return (
    <div className="page narrow">
      <BackLink to="/settings">Settings</BackLink>
      <PageHead title="Users" lead="Each person has their own documents and tablets." />
      <Users />
    </div>
  );
}
