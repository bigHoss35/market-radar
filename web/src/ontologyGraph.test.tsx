import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { OntologyGraph } from "./components/OntologyGraph";
import { neighborhood, ontologyModel, ontologyNodes, projectNode } from "./ontologyGraph";

describe("named ontology exploration", () => {
  it("only projects existing edges and caps neighborhood size", () => {
    for (const node of ontologyModel.nodes) {
      const local = neighborhood(node.id, 500);
      expect(local.nodes.length).toBeLessThanOrEqual(51);
      const ids = new Set(local.nodes.map((item) => item.id));
      for (const edge of local.edges) {
        expect(ids.has(edge.source) && ids.has(edge.target)).toBe(true);
        expect(ontologyModel.edges).toContain(edge);
      }
    }
    expect(neighborhood("missing").selected.id).toBe(ontologyModel.defaultNode);
    expect(neighborhood(ontologyModel.defaultNode, -2).nodes).toHaveLength(1);
  });

  it("rotates true 3D positions, bounds zoom and keeps the selected node centered", () => {
    expect(projectNode(0, 12, 2, 1, 20)).toEqual({ x: 400, y: 280, scale: 1, depth: 0 });
    expect(projectNode(2, 12, 0, 0, 1)).not.toEqual(projectNode(2, 12, .5, .2, 1));
    expect(projectNode(2, 12, 0, 0, 20)).toEqual(projectNode(2, 12, 0, 0, 1.25));
    for (let count = 2; count <= 51; count++) {
      for (let i = 1; i < count; i++) {
        expect(Object.values(projectNode(i, count, -.8, .7, 1)).every(Number.isFinite)).toBe(true);
      }
    }
  });

  it("reveals identity, navigates relationships and retraces the path", () => {
    render(<OntologyGraph />);
    expect(screen.getByText("Model definitions—not live company records.")).toBeInTheDocument();
    expect(screen.queryByText(ontologyModel.defaultNode)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Identity & source" }));
    expect(screen.getByText(ontologyModel.defaultNode)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Explore legal entity" }));
    expect(screen.getByRole("heading", { name: "legal entity" })).toHaveFocus();
    expect(screen.queryByText(ontologyModel.defaultNode)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "← company" }));
    expect(screen.getByRole("heading", { name: "company" })).toBeInTheDocument();
  });

  it("searches all named concepts without fabricating unknown nodes", () => {
    render(<OntologyGraph />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "common stock" } });
    fireEvent.click(screen.getByRole("button", { name: /common stock Type/i }));
    expect(screen.getByRole("heading", { name: "common stock" })).toBeInTheDocument();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "nonexistent-xyzz" } });
    expect(screen.getByText("No matching concept.")).toBeInTheDocument();
    expect(ontologyNodes.has("nonexistent-xyzz")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "How to read this" }));
    expect(screen.getByText(/does not run a reasoner/)).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Selected concept" })).getByRole("heading", { name: "common stock" })).toBeInTheDocument();
  });
});
