import nesso, { Button, Column, Item, Text } from "nesso";

export const commands = {
  check: ({ concept }: { concept: string }) => {
    const fields = { concept: { "@id": concept }, at: nesso.now() };
    nesso.apply([{ create: "my-plugin.check", id: crypto.randomUUID(), fields }]);
  },
};

export const views = {
  list: (view, { project, selection }) => {
    const members = nesso.list("membership", { project: { "@id": project } }, ["concept"]);
    const checked = new Set(
      nesso.list("my-plugin.check", {}, ["concept"]).map(({ fields }) => fields.concept["@id"]),
    );
    const [concept] = selection;
    const check = () => nesso.run("my-plugin.check", { concept });
    return (
      <Column gap={12} padding={24}>
        <Text size="title">{nesso.get(project, ["name"]).fields.name}</Text>
        {members.map(({ fields }) => {
          const id = fields.concept["@id"];
          return (
            <Item
              key={id}
              selected={selection.includes(id)}
              detail={checked.has(id) ? "checked" : ""}
              onPress={() => nesso.select([id])}
            >
              {nesso.get(id, ["name"]).fields.name}
            </Item>
          );
        })}
        <Button variant="primary" disabled={!concept} onPress={check}>
          Check
        </Button>
      </Column>
    );
  },
};
