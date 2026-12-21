import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { loadSecurityMaster } from "../api";
import design from "../config/workspace-design.json";
import { CompanyResults } from "./CompanyResults";
import { TopicExplorer } from "./TopicExplorer";

describe("quiet company paths", () => {
  it("reveals a bounded batch, preserves evidence, and returns keyboard focus", async () => {
    const seed = (await loadSecurityMaster("snapshot")).entries[0]!;
    const entries = Array.from({ length: design.companyRevealCount + 2 }, (_, index) => ({ ...seed, claim_id: `claim-${index}`, company_name: `Fictional company ${index}` }));
    const before = JSON.stringify(entries);
    render(<CompanyResults entries={entries} />);
    const menu = within(screen.getByRole("navigation", { name: "Saved company claims" }));
    expect(menu.getAllByRole("button")).toHaveLength(design.companyRevealCount);
    expect(screen.queryByText("Projected security")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show more companies" }));
    expect(menu.getAllByRole("button")).toHaveLength(entries.length);
    expect(screen.queryByRole("button", { name: "Show more companies" })).not.toBeInTheDocument();
    const lastName = entries.at(-1)!.company_name;
    fireEvent.click(menu.getByRole("button", { name: new RegExp(lastName) }));
    expect(screen.getByRole("heading", { name: lastName })).toHaveFocus();
    expect(screen.queryByText("Fictional company 0")).not.toBeInTheDocument();
    expect(screen.getByText(seed.security_id)).toBeInTheDocument();
    expect(screen.getByText(seed.symbol_assignment_id)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "All companies" }));
    expect(screen.getByRole("button", { name: new RegExp(lastName) })).toHaveFocus();
    expect(JSON.stringify(entries)).toBe(before);
  });

  it("does not invent companies when no claim matches", () => {
    render(<CompanyResults entries={[]} />);
    expect(screen.getByText("No provider claim matched that search.")).toBeInTheDocument();
    expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
  });

  it("gives nested paths unique heading identities and leaves external actions explicit", () => {
    const action = vi.fn();
    render(<TopicExplorer menuLabel="Outer" topics={[
      { id: "storage", label: "Storage", content: <TopicExplorer menuLabel="Inner" topics={[{ id: "hot", label: "Hot", content: <p>Stored objects</p> }]} /> },
      { id: "action", label: "Open another tool", onOpen: action }
    ]} />);
    expect(action).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Storage" }));
    fireEvent.click(screen.getByRole("button", { name: "Hot" }));
    const headings = screen.getAllByRole("heading");
    expect(new Set(headings.map((heading) => heading.id)).size).toBe(2);
    fireEvent.click(within(screen.getByRole("region", { name: "Storage" })).getAllByRole("button", { name: "All topics" })[0]!);
    fireEvent.click(screen.getByRole("button", { name: "Open another tool" }));
    expect(action).toHaveBeenCalledTimes(1);
  });
});
