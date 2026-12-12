import Container from "react-bootstrap/Container";
import Stack from "react-bootstrap/Stack";
import UserList from "./UserList";
import ServerLog from "./ServerLog";

const Home = () => {
  return (
    <Container fluid>
      <Stack>
          <UserList />
          <ServerLog />
      </Stack>
    </Container>
  );
};

export default Home;
